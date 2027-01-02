// SPDX-License-Identifier: GPL-3.0-only
//! Validate edits before TextEdit handles them. Its native `char_limit`
//! truncates scalar values after deleting the selection and marks even a
//! rejected edit as changed, neither of which implements maxLengthReject.

use egui::{
    Event, Galley, Id, ImeEvent, Key, Modifiers, TextBuffer, TextEdit, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};
use std::{borrow::Cow, sync::Arc};

#[cfg(feature = "accesskit")]
mod accesskit;
#[cfg(feature = "accesskit")]
pub(crate) use accesskit::accesskit_focus;
mod grapheme;
pub(crate) use grapheme::Buffer;
mod password;
pub(crate) use password::PasswordSession;
pub mod query;

// Apply the same primary-face baseline as a hint without changing the
// row box, selection, hit targets and IME rect in native editor coordinates.
pub(crate) fn align_ink(
    ui: &Ui,
    style: crate::typography::TextStyle,
    line: Arc<Galley>,
) -> Arc<Galley> {
    let y = style.galley_offset(ui, &line).y;
    if y == 0. {
        return line;
    }
    // Reuse a shifted row while the source galley is cached. The weak
    // reference reserves its address even if fonts change between passes.
    type Rows = egui::cache::FramePublisher<(usize, u32), (std::sync::Weak<Galley>, Arc<Galley>)>;
    let key = (Arc::as_ptr(&line) as usize, y.to_bits());
    ui.memory_mut(|memory| {
        let cache = memory.caches.cache::<Rows>();
        let pair = cache.get(&key).cloned().unwrap_or_else(|| {
            let mut aligned = line.clone();
            shift_ink(&mut aligned, y);
            (Arc::downgrade(&line), aligned)
        });
        let result = pair.1.clone();
        cache.set(key, pair);
        result
    })
}

// Shift the displayed glyphs before TextEdit adds selection rectangles.
// Passwords can also use this without retaining a transformed galley.
pub(crate) fn shift_ink(line: &mut Arc<Galley>, y: f32) {
    if y == 0. {
        return;
    }
    let delta = egui::vec2(0., y);
    let aligned = Arc::make_mut(line);
    for placed in &mut aligned.rows {
        let row = Arc::make_mut(&mut placed.row);
        for glyph in &mut row.glyphs {
            glyph.pos.y += y;
        }
        row.visuals.mesh.translate(delta);
        row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(delta);
    }
    aligned.mesh_bounds = aligned.mesh_bounds.translate(delta);
}

pub(crate) type EditCheck<'a> = dyn Fn(&str, CCursorRange, &str, CCursorRange) -> bool + 'a;

pub(crate) struct Rules<'a> {
    pub read_only: bool,
    pub password: bool,
    pub pending: bool,
    pub margin: egui::Margin,
    pub single: bool,
    pub enter_inserts: bool,
    pub char_limit: usize,
    pub limit: Option<usize>,
    pub accept: Option<fn(&str) -> bool>,
    pub edit: Option<&'a EditCheck<'a>>,
    pub transform: Option<&'a dyn Fn(&str) -> String>,
}

impl Rules<'_> {
    fn checks_history(&self) -> bool {
        self.edit.is_some()
            || self.accept.is_some()
            || self.limit.is_some()
            || self.char_limit < usize::MAX
    }

    // A historical snapshot already includes any insertion transform. Never
    // run it twice or truncate the snapshot when the constraints have changed.
    fn allows_restore(
        &self,
        before: &str,
        from: CCursorRange,
        after: &str,
        to: CCursorRange,
    ) -> bool {
        if self
            .limit
            .is_some_and(|limit| after.encode_utf16().count() > limit)
            || (self.char_limit < usize::MAX && after.chars().count() > self.char_limit)
        {
            return false;
        }
        self.accept.is_none_or(|accept| {
            let inserted = restored_fragment(before, from, after, to);
            inserted.is_empty() || accept(inserted)
        })
    }
}

// Validate only the replacement, excluding any unchanged prefix or suffix
// (for instance a fixed unit alongside editable digits).
fn restored_fragment<'a>(
    before: &str,
    from: CCursorRange,
    after: &'a str,
    to: CCursorRange,
) -> &'a str {
    // Replacing a selection can preserve part of the selected text. When
    // the other snapshot has the matching end caret, validate the entire
    // replacement, including any shared characters inside the selection.
    let from = from.as_sorted_char_range();
    let to = to.as_sorted_char_range();
    if before != after && from.is_empty() != to.is_empty() {
        let start = if from.is_empty() {
            to.start
        } else {
            from.start
        };
        if start <= from.end
            && start <= to.end
            && before.chars().take(start).eq(after.chars().take(start))
            && before.chars().skip(from.end).eq(after.chars().skip(to.end))
        {
            return egui::text_selection::text_cursor_state::slice_char_range(after, start..to.end);
        }
    }
    // Coalesced edits need not describe a single replacement.
    fn common_bytes(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> usize {
        a.zip(b)
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum()
    }
    let start = common_bytes(before.chars(), after.chars());
    let tail = common_bytes(before[start..].chars().rev(), after[start..].chars().rev());
    &after[start..after.len() - tail]
}

/// Marked IME text lives in the editor, not the borrowed model or its undo
/// history. Keep the exact pre-composition selection, including its direction.
#[derive(Clone, Default)]
struct Mark {
    frame: u64,
    password: bool,
    base: Option<(String, CCursorRange)>,
    text: String,
}

// egui keeps focus and frame counters per viewport but shares its temporary
// data map. A sibling editor with the same id must not inherit a candidate
// or clear it (and its horizontal origin) when that window loses focus.
fn mark_key(ctx: &egui::Context, id: Id) -> Id {
    crate::list_popup::viewport_key(ctx, id.with("marked-input"))
}

fn offset_key(ctx: &egui::Context, id: Id) -> Id {
    crate::list_popup::viewport_key(ctx, id.with("editor-offset"))
}

// Keep the public id for focus, Response and native TextEdit access. egui
// stores the cursor, undoer and single-line scroll offset under that id in
// the shared data map. Swap them only when a sibling viewport uses this id,
// before either a caller-supplied state or an IME preview replaces it.
#[derive(Clone, Copy)]
struct EditorOwner(egui::ViewportId);

#[derive(Clone)]
struct ParkedEditor(TextEditState);

// IdTypeMap outlives native windows. Keep only the keys we need to release
// when a child disappears, including scroll areas with parent-dependent ids.
#[derive(Clone, Default)]
struct ChildEditors {
    parent: egui::ViewportId,
    ids: egui::IdMap<()>,
    scrolls: egui::IdMap<()>,
}

#[derive(Clone, Default)]
struct EditorViewports {
    installed: bool,
    children: egui::ViewportIdMap<ChildEditors>,
}

pub(crate) fn remember_child_scroll(ctx: &egui::Context, scroll: Id) {
    let viewport = ctx.viewport_id();
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<EditorViewports>(Id::NULL)
            .children
            .entry(viewport)
            .or_default()
            .scrolls
            .insert(scroll, ());
    });
}

fn release_closed_editors(ctx: &egui::Context) {
    // A deferred parent can close and reopen a child while the root sleeps.
    // Inspect the previous window list before either parent can reuse the id.
    if ctx.current_pass_index() != 0 {
        return;
    }
    let current = ctx.viewport_id();
    let mut children = ctx.data_mut(|data| {
        std::mem::take(
            &mut data
                .get_temp_mut_or_default::<EditorViewports>(Id::NULL)
                .children,
        )
    });
    if children.is_empty() {
        return;
    }
    children.retain(|&viewport, editors| {
        if (current != egui::ViewportId::ROOT && current != editors.parent)
            || ctx.input(|i| i.raw.viewports.contains_key(&viewport))
        {
            return true;
        }
        ctx.data_mut(|data| {
            for &id in editors.ids.keys() {
                if data
                    .get_temp::<EditorOwner>(id)
                    .is_some_and(|owner| owner.0 == viewport)
                {
                    data.remove::<EditorOwner>(id);
                    data.remove::<TextEditState>(id);
                }
                data.remove::<ParkedEditor>(id.with(viewport));
                data.remove::<Mark>(id.with("marked-input").with(viewport));
                data.remove::<f32>(id.with("editor-offset").with(viewport));
            }
            for &scroll in editors.scrolls.keys() {
                data.remove::<egui::scroll_area::State>(scroll);
            }
        });
        false
    });
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<EditorViewports>(Id::NULL)
            .children = children
    });
}

pub(crate) fn activate_editor(ctx: &egui::Context, id: Id) {
    let viewport = ctx.viewport_id();
    let parent = (viewport != egui::ViewportId::ROOT).then(|| ctx.parent_viewport_id());
    let install = ctx.data_mut(|data| {
        let install = if let Some(parent) = parent {
            let views = data.get_temp_mut_or_default::<EditorViewports>(Id::NULL);
            let child = views.children.entry(viewport).or_default();
            child.parent = parent;
            child.ids.insert(id, ());
            !std::mem::replace(&mut views.installed, true)
        } else {
            false
        };
        let previous = data.get_temp::<EditorOwner>(id).map(|owner| owner.0);
        if previous == Some(viewport) {
            return install;
        }
        data.insert_temp(id, EditorOwner(viewport));
        if let Some(previous) = previous
            && let Some(state) = data.get_persisted::<TextEditState>(id)
        {
            data.insert_temp(id.with(previous), ParkedEditor(state));
        }
        // A closed window can leave no live owner but a parked sibling.
        let key = id.with(viewport);
        if let Some(saved) = data.get_temp::<ParkedEditor>(key) {
            data.remove::<ParkedEditor>(key);
            data.insert_persisted(id, saved.0);
        } else if previous.is_some() {
            data.remove::<TextEditState>(id);
        }
        install
    });
    if install {
        ctx.on_begin_pass("miuix::editor_viewports", Arc::new(release_closed_editors));
    }
}

pub(crate) struct Preview {
    pub text: String,
    pub state: TextEditState,
}

pub(crate) struct Batch {
    pub original: Vec<Event>,
    pub submit: bool,
    pub clears_text: bool,
    paste: Option<Box<PasteHistory>>,
}

type PasteHistory = egui::util::undoer::Undoer<(CCursorRange, String)>;

// Compose uses NeverMerge for clipboard paste. Inspect the original events
// before the filter translates IME commits and line breaks into Paste.
fn standalone_paste(events: &[Event]) -> bool {
    let mut edits = events.iter().filter(|e| editor_event(e) || editing_key(e));
    matches!(edits.next(), Some(Event::Paste(s)) if !s.is_empty()) && edits.next().is_none()
}

fn before_paste(state: &TextEditState, text: &str) -> Box<PasteHistory> {
    let mut history = state.undoer();
    history.add_undo(&(selection(state, text), text.to_owned()));
    Box::new(history)
}

impl Batch {
    pub(crate) fn finish(self, ui: &Ui, out: &mut egui::text_edit::TextEditOutput, text: &str) {
        if let Some(mut history) = self.paste
            && out.response.changed()
        {
            // Commit the actual model and source selection, including limits
            // and input transformations. add_undo by itself keeps stale redo.
            let after = (selection(&out.state, text), text.to_owned());
            history.feed_state(ui.input(|i| i.time), &after);
            history.add_undo(&after);
            out.state.set_undoer(*history);
        }
        ui.input_mut(|input| input.events = self.original);
    }
}

fn selection(state: &TextEditState, text: &str) -> CCursorRange {
    let len = text.chars().count();
    let mut range = state
        .cursor
        .char_range()
        .unwrap_or(CCursorRange::one(CCursor::new(len)));
    range.primary.index = range.primary.index.min(len);
    range.secondary.index = range.secondary.index.min(len);
    range
}

// A host can keep the same native IME owner when a password editor is
// replaced by a regular editor with the same id. Consume the unfinished
// composition through its terminal event. On Windows a commit can itself
// be preceded by Enabled. Keep subsequent edits in the same batch intact.
fn discard_old_composition(ui: &Ui) -> bool {
    ui.input_mut(|input| {
        for event in &mut input.events {
            match event {
                Event::Ime(ImeEvent::Commit(_) | ImeEvent::Disabled) => {
                    *event = Event::Ime(ImeEvent::Disabled);
                    return false;
                }
                Event::Ime(ImeEvent::Preedit(_)) => *event = Event::Ime(ImeEvent::Disabled),
                Event::WindowFocused(false) => return false,
                _ => {}
            }
        }
        true
    })
}

/// Use a temporary native editor for preedit, so even a long composition
/// cannot create a checkpoint containing partially typed phonetic input.
pub(crate) fn preview_with_mode(
    ui: &Ui,
    id: Id,
    text: &str,
    active: bool,
    single_line: bool,
    password: bool,
) -> Option<Preview> {
    let key = mark_key(ui.ctx(), id);
    if !active || !ui.memory(|m| m.has_focus(id)) || !ui.input(|i| i.focused) {
        ui.data_mut(|d| d.remove::<Mark>(key));
        return None;
    }
    let frame = ui.ctx().cumulative_frame_nr();
    let mut pending = ui
        .data_mut(|d| d.remove_temp::<Mark>(key))
        .filter(|pending| {
            // A layout retry belongs to the same frame. A later mount or a
            // focus transfer must never revive another editor's phonetic input.
            let elapsed = frame.wrapping_sub(pending.frame);
            elapsed == 0 || (elapsed == 1 && ui.memory(|m| m.had_focus_last_frame(id)))
        });
    if pending
        .as_ref()
        .is_some_and(|p| p.password != password || p.text.is_empty())
    {
        pending = None;
        if discard_old_composition(ui) {
            ui.data_mut(|d| {
                d.insert_temp(
                    key,
                    Mark {
                        frame,
                        password,
                        ..Default::default()
                    },
                )
            });
            return None;
        }
    }
    let mark = ui.input(|i| {
        i.events.iter().rev().find_map(|event| match event {
            Event::Ime(ImeEvent::Preedit(s)) => Some(s.clone()),
            #[cfg(feature = "accesskit")]
            _ if accesskit::targeted(id, event) => Some(String::new()),
            Event::Cut if password => None,
            Event::Ime(ImeEvent::Commit(_) | ImeEvent::Disabled)
            | Event::PointerButton { pressed: true, .. }
            | Event::WindowFocused(false)
            | Event::Text(_)
            | Event::Paste(_)
            | Event::Cut
            | Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } => Some(String::new()),
            _ => None,
        })
    });
    if mark.as_deref() == Some("") || (mark.is_none() && pending.is_none()) {
        return None;
    }
    let state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let range = selection(&state, text);
    let pending = pending.filter(|p| {
        p.base
            .as_ref()
            .is_none_or(|(s, r)| s == text && *r == range)
    });
    let mut pending = if let Some(mark) = mark {
        let first_mark = pending.is_none();
        // Keep one copy of the original query through successive updates.
        let mut pending = pending.unwrap_or_default();
        pending.frame = frame;
        pending.password = password;
        pending.text = mark;
        // A commit or a selection shortcut can precede the first preedit in
        // the same OS batch. Let the real editor handle it before anchoring
        // the mark. Candidate keys still belong to the IME.
        if ui.input(|i| {
            if first_mark
                && i.events
                    .iter()
                    .take_while(|e| !matches!(e, Event::Ime(_)))
                    .any(|e| match e {
                        #[cfg(feature = "accesskit")]
                        _ if accesskit::targeted(id, e) => true,
                        Event::Copy => !password,
                        Event::Key { .. } => editor_event(e) && !candidate_key(e),
                        _ => false,
                    })
            {
                return true;
            }
            i.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Ime(ImeEvent::Commit(_)) | Event::Text(_) | Event::Paste(_)
                ) || (!password && matches!(e, Event::Cut))
            })
        }) {
            pending.base = None;
            ui.data_mut(|d| d.insert_temp(key, pending));
            ui.ctx().request_repaint();
            return None;
        }
        pending
    } else {
        let mut pending = pending?;
        pending.frame = frame;
        pending
    };
    // A field can change its line limits during composition. Keep the original
    // candidate, but display the same breaks as a commit under the current mode.
    if single_line && matches!(pending.text.as_str(), "\r" | "\n") {
        return None;
    }
    let marked = if single_line && pending.text.contains(['\r', '\n']) {
        Cow::Owned(pending.text.replace(['\r', '\n'], " "))
    } else {
        Cow::Borrowed(pending.text.as_str())
    };
    // The private password session already checks the value and selection.
    if !password {
        pending.base.get_or_insert_with(|| (text.into(), range));
    }
    let mut display = text.to_owned();
    let start = display.delete_selected(&range);
    let mut end = start;
    display.insert_text_at(&mut end, &marked, usize::MAX);
    let mut shadow = TextEditState::default();
    shadow
        .cursor
        .set_char_range(Some(CCursorRange::two(start, end)));
    TextEdit::store_state(ui.ctx(), id, shadow);
    ui.data_mut(|d| d.insert_temp(key, pending));
    Some(Preview {
        text: display,
        state,
    })
}

fn mutates(event: &Event) -> bool {
    match event {
        Event::Key {
            key,
            modifiers,
            pressed: true,
            ..
        } => {
            matches!(key, Key::Backspace | Key::Delete)
                || (modifiers.command && matches!(key, Key::Z | Key::Y))
                || (modifiers.ctrl && matches!(key, Key::H | Key::K | Key::U | Key::W))
        }
        Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Ime(_) => true,
        _ => false,
    }
}

// Egui applies the previous frame's horizontal scroll or alignment offset
// before handling a pointer press. TextEditState keeps this value private.
pub(crate) fn remember_offset(ui: &Ui, id: Id, x: f32) {
    let key = offset_key(ui.ctx(), id);
    ui.data_mut(|d| *d.get_temp_mut_or_default::<f32>(key) = x);
}

pub(crate) fn remembered_offset(ui: &Ui, id: Id) -> f32 {
    let key = offset_key(ui.ctx(), id);
    ui.data(|d| d.get_temp::<f32>(key).unwrap_or_default())
}

/// TextEdit publishes viewport points during layout. A recorded overlay can
/// still move its rows before painting. Adjust only the layer that owns the
/// editor: an inner popup already has its own viewport transform.
pub(crate) fn replay_ime(
    ctx: &egui::Context,
    layer: egui::LayerId,
    recorded: egui::emath::TSTransform,
    painted: egui::emath::TSTransform,
) {
    if recorded != painted
        && recorded.is_valid()
        && painted.is_valid()
        && ctx.output(|o| o.ime.is_some())
        && let Some(id) = ctx.memory(|m| m.focused())
        && ctx.read_response(id).is_some_and(|r| r.layer_id == layer)
    {
        let delta = painted * recorded.inverse();
        ctx.output_mut(|o| {
            if let Some(ime) = &mut o.ime {
                ime.rect = delta * ime.rect;
                ime.cursor_rect = delta * ime.cursor_rect;
            }
        });
    }
}

fn editing_key(event: &Event) -> bool {
    matches!(
        event,
        Event::Key {
            key: Key::Enter | Key::ArrowLeft | Key::ArrowRight,
            pressed: true,
            ..
        }
    )
}

// TextEdit reads its events without removing them. If a change or keyboard
// action moves focus later in this pass, the next field must not repeat the
// insertion or the selection that preceded it. Keep unrelated app shortcuts.
fn editor_event(event: &Event) -> bool {
    match event {
        Event::Copy => true,
        Event::Key {
            pressed: true,
            key: Key::A,
            modifiers,
            ..
        } => modifiers.command,
        Event::Key {
            pressed: true,
            key:
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End,
            ..
        } => true,
        _ => mutates(event),
    }
}

// An AltGr character can arrive as a Ctrl+Alt physical fallback key followed
// by Text. egui also treats these letters as Select All, undo/redo or Emacs
// deletions. Its logical command matcher accepts extra Alt and Shift keys.
fn altgr_edit_key(event: &Event) -> bool {
    matches!(
        event,
        Event::Key {
            key: Key::A | Key::H | Key::K | Key::U | Key::W | Key::Y | Key::Z,
            modifiers,
            pressed: true,
            ..
        } if modifiers.ctrl && modifiers.alt
    )
}

// Let egui handle unfiltered typing, paste and native history directly.
// No speculative layout or pasted-string clone. Only a standalone ordinary
// paste needs a snapshot of the history preceding the native edit.
fn native_batch(
    events: &[Event],
    rules: &Rules<'_>,
    state: &TextEditState,
    text: &str,
) -> Option<Batch> {
    let mut history = false;
    for event in events {
        match event {
            Event::Text(text)
                if rules.transform.is_none() && (!rules.single || !text.contains(['\r', '\n'])) => {
            }
            Event::Paste(_) if rules.transform.is_none() => {}
            _ if history_action(event).is_some() => history = true,
            _ if mutates(event) || editing_key(event) || altgr_edit_key(event) => return None,
            _ => {}
        }
    }
    Some(Batch {
        original: events
            .iter()
            .filter(|e| !editor_event(e))
            .cloned()
            .collect(),
        submit: false,
        // The caller removes the hint if the restored value is nonempty.
        clears_text: history && !text.is_empty(),
        paste: (!rules.password && standalone_paste(events)).then(|| before_paste(state, text)),
    })
}

fn candidate_key(event: &Event) -> bool {
    matches!(
        event,
        Event::Key {
            key: Key::Enter
                | Key::Backspace
                | Key::Delete
                | Key::ArrowLeft
                | Key::ArrowRight
                | Key::ArrowUp
                | Key::ArrowDown,
            pressed: true,
            ..
        }
    )
}

// egui's pointer_interaction checks the frame's final Shift state. The
// native host can receive a Shift release between the press and the redraw.
// Use the press snapshot only while resolving the editor's selection.
struct PressShift(egui::Context, bool);

impl Drop for PressShift {
    fn drop(&mut self) {
        self.0.input_mut(|i| i.modifiers.shift = self.1);
    }
}

fn press_shift(ui: &Ui, id: Id) -> Option<PressShift> {
    let shift = ui.input(|i| {
        if !i.pointer.primary_pressed() {
            return None;
        }
        i.events
            .iter()
            .rev()
            .find_map(|event| match event {
                Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                    ..
                } => Some(modifiers.shift),
                _ => None,
            })
            .filter(|shift| *shift != i.modifiers.shift)
    })?;
    // A sibling's layouter can read the current modifiers. Only the hovered
    // editor will take egui's press-to-select branch.
    if !ui
        .ctx()
        .interaction_snapshot(|hits| hits.hovered.contains(&id))
    {
        return None;
    }
    let previous = ui.input_mut(|i| std::mem::replace(&mut i.modifiers.shift, shift));
    Some(PressShift(ui.ctx().clone(), previous))
}

pub(crate) fn show_editor(
    ui: &mut Ui,
    id: Id,
    editor: TextEdit<'_>,
) -> egui::text_edit::TextEditOutput {
    let _shift = press_shift(ui, id);
    editor.show(ui)
}

/// Temporarily filter this editor's events and return those to restore.
pub(crate) fn filter(
    ui: &Ui,
    id: Id,
    text: &str,
    rules: Rules<'_>,
    layout: impl Fn(&str) -> Arc<Galley>,
) -> Option<Batch> {
    let (addressed, editing) = ui.input(|i| {
        #[cfg(feature = "accesskit")]
        let addressed = i.events.iter().any(|e| accesskit::targeted(id, e));
        #[cfg(not(feature = "accesskit"))]
        let addressed = false;
        // Copy and selection shortcuts can be the entire edit batch.
        // Consume them even when a later shortcut moves focus this pass.
        let editing = !i.events.is_empty()
            && (rules.pending || i.events.iter().any(|e| editor_event(e) || editing_key(e)));
        (addressed, editing)
    });
    if !addressed && !editing {
        return None;
    }
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let mut pointer_focus = false;
    // TextEdit updates focus and selection *before* dispatching keyboard
    // events. Use the same hit result and native cursor logic for this batch.
    if let Some(response) = ui.ctx().read_response(id)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let x = remembered_offset(ui, id);
        let origin = (response.rect - rules.margin).min + egui::vec2(x, 0.);
        let galley = layout(text);
        let hit = galley.cursor_from_pos(pos - origin);
        let _shift = press_shift(ui, id);
        let interacted = state.cursor.pointer_interaction(
            ui,
            &response,
            hit,
            &galley,
            ui.ctx().is_being_dragged(id),
        );
        pointer_focus = response.clicked() || interacted;
    }
    // read_response can surrender focus on a press in another editor.
    // Leave this batch intact for that editor, even if it renders later.
    if !pointer_focus && !ui.memory(|m| m.has_focus(id)) {
        #[cfg(feature = "accesskit")]
        if addressed {
            ui.input_mut(|i| i.events.retain(|e| !accesskit::targeted(id, e)));
        }
        return None;
    }
    // egui suppresses copying a password to the clipboard but still deletes
    // the selected text on Cut. Consume both commands before simulating edits.
    // Leave selection changes and intentional erasures in their original order.
    if rules.password
        && ui.input_mut(|i| {
            i.events.retain(|e| !matches!(e, Event::Cut | Event::Copy));
            i.events.is_empty()
        })
    {
        return None;
    }
    if !addressed
        && !rules.pending
        && !rules.read_only
        && !rules.checks_history()
        && let Some(batch) = ui.input(|i| native_batch(&i.events, &rules, &state, text))
    {
        return Some(batch);
    }
    let events = if rules.pending {
        // Nothing is dispatched to the temporary editor, so avoid copying
        // the IME strings and allocating a second event list for it.
        Vec::new()
    } else {
        ui.input(|i| i.events.clone())
    };
    let clipboard = !rules.password && !rules.read_only && standalone_paste(&events);
    let mut shortcuts = events
        .iter()
        .filter(|e| history_action(e).is_some())
        .count();
    let ime = rules.pending
        || events.iter().any(|e| {
            matches!(
                e,
                Event::Ime(ImeEvent::Commit(_) | ImeEvent::Preedit(_) | ImeEvent::Disabled)
            )
        });
    let mut submit = false;
    let mut clears_text = false;
    let mut filtered = Vec::with_capacity(events.len());
    let mut app_shortcuts = Vec::new();
    // The shadow selection over a phonetic mark is for rendering only.
    // Never let clipboard commands, arrows or deletes act on it.
    if !rules.pending {
        let mut cursor = selection(&state, text);
        let mut proposal = Cow::Borrowed(text);
        #[cfg(feature = "accesskit")]
        let mut valid_selection = true;
        let mut deferred_mark = false;
        let mut history = (shortcuts > 0 && !rules.read_only).then(|| {
            let mut history = state.undoer();
            history.feed_state(ui.input(|i| i.time), &(cursor, proposal.to_string()));
            history
        });
        let mut keep = |event: &mut Event, filtered: &mut Vec<Event>| {
            if rules.read_only {
                if matches!(event, Event::Cut) {
                    *event = Event::Copy;
                }
                if mutates(event)
                    || matches!(
                        event,
                        Event::Key {
                            key: Key::Enter,
                            ..
                        }
                    )
                {
                    return false;
                }
            }
            // Only the commit replaces the original selection. Preedit is
            // rendered on a temporary buffer without changing undo history.
            match event {
                Event::Ime(ImeEvent::Commit(s)) if !matches!(s.as_str(), "" | "\n" | "\r") => {
                    *event = Event::Paste(std::mem::take(s));
                }
                Event::Ime(ImeEvent::Preedit(s)) => {
                    deferred_mark = !s.is_empty();
                    return false;
                }
                Event::Ime(_) => return false,
                // As in egui's native IME mode, candidate selection and
                // correction keystrokes belong to the IME, not the buffer.
                _ if ime
                    && (candidate_key(event)
                        || matches!(event, Event::Key { repeat: true, .. })) =>
                {
                    return false;
                }
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } => {
                    if (rules.enter_inserts && modifiers.is_none())
                        || (!rules.single && *modifiers == Modifiers::SHIFT)
                    {
                        *event = Event::Paste("\n".into());
                    } else {
                        submit |= modifiers.is_none() && !*repeat;
                        return false;
                    }
                }
                _ => {}
            }
            // Process ranges and replacements in queue order, before the
            // next native key or paste is validated. An accessibility erase
            // isn't a Delete key belonging to the IME candidate window.
            #[cfg(feature = "accesskit")]
            let select_all = if accesskit::targeted(id, event)
                && let Event::AccessKitActionRequest(request) = event
            {
                use egui::accesskit::{Action, ActionData};
                if request.action == Action::SetTextSelection {
                    let galley = layout(&proposal);
                    valid_selection = matches!(&request.data,
                        Some(ActionData::SetTextSelection(range)) if accesskit::valid(id, &galley, range))
                        && cursor.on_event(ui.ctx().os(), event, &galley, id);
                    return valid_selection;
                }
                let all = request.action == Action::SetValue;
                if rules.read_only || (!all && !valid_selection) {
                    return false;
                }
                let Some(ActionData::Value(value)) = request.data.take() else {
                    return false;
                };
                let Some(edit) = accesskit::replacement(value, all || !cursor.is_empty()) else {
                    return false;
                };
                *event = edit;
                all
            } else {
                false
            };
            #[cfg(not(feature = "accesskit"))]
            let select_all = false;
            let previous = if select_all {
                CCursorRange::select_all(&layout(&proposal))
            } else {
                cursor
            };
            let accept = |next: &str, range| {
                rules
                    .edit
                    .is_none_or(|f| f(&proposal, previous, next, range))
            };
            if let (Some(redo), Some(history)) = (history_action(event), history.as_mut()) {
                // The mirror can be discarded after the last shortcut. Only
                // save it for rollback if another shortcut might need it.
                shortcuts -= 1;
                let rollback = (shortcuts > 0 && rules.checks_history()).then(|| history.clone());
                let current = (cursor, proposal.to_string());
                let target = if redo {
                    history.redo(&current)
                } else {
                    history.undo(&current)
                };
                let Some((range, next)) = target else {
                    return true;
                };
                if !rules.allows_restore(&proposal, cursor, next, *range) || !accept(next, *range) {
                    if let Some(previous) = rollback {
                        *history = previous;
                    }
                    return false;
                }
                cursor = *range;
                proposal = Cow::Owned(next.clone());
                return true;
            }
            let (next, range) = match event {
                Event::Text(s) if matches!(s.as_str(), "\n" | "\r") => return true,
                Event::Text(s) | Event::Paste(s) if !s.is_empty() => {
                    if let Some(transform) = rules.transform {
                        *s = transform(s);
                        if s.is_empty() {
                            return false;
                        }
                    }
                    if rules.single && s.contains(['\r', '\n']) {
                        *s = s.replace(['\r', '\n'], " ");
                    }
                    if rules.accept.is_some_and(|accept| !accept(s)) {
                        return false;
                    }
                    let mut next = proposal.to_string();
                    let mut end = next.delete_selected(&previous);
                    if let Some(limit) = rules.limit
                        && next
                            .encode_utf16()
                            .count()
                            .saturating_add(s.encode_utf16().count())
                            > limit
                    {
                        return false;
                    }
                    if rules.char_limit < usize::MAX {
                        let available = rules.char_limit.saturating_sub(next.chars().count());
                        let full_len = s.len();
                        grapheme::truncate(s, available);
                        // A valid insertion can have an invalid prefix. Keep the
                        // full-input veto and also check what would reach history.
                        if s.is_empty()
                            || (s.len() != full_len
                                && rules.accept.is_some_and(|accept| !accept(s)))
                        {
                            return false;
                        }
                    }
                    next.insert_text_at(&mut end, s, rules.char_limit);
                    // A transform can produce a newline from a typed key.
                    // TextEdit discards direct Text("\n"), but accepts paste.
                    if matches!(s.as_str(), "\n" | "\r") {
                        *event = Event::Paste(std::mem::take(s));
                    }
                    (next, CCursorRange::one(end))
                }
                Event::Cut if !cursor.is_empty() => {
                    let mut next = proposal.to_string();
                    let range = CCursorRange::one(next.delete_selected(&cursor));
                    (next, range)
                }
                Event::Key {
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    // A printable key normally precedes a separate Text event.
                    // Only navigation and deletion need the previous galley.
                    if !modifiers.ctrl && !editor_event(event) {
                        return true;
                    }
                    let galley = layout(&proposal);
                    let steps = grapheme::arrow_steps(&proposal, cursor, event);
                    for _ in 1..steps {
                        cursor.on_event(ui.ctx().os(), event, &galley, id);
                        filtered.push(event.clone());
                    }
                    if cursor.on_event(ui.ctx().os(), event, &galley, id) || !mutates(event) {
                        return true;
                    }
                    let mut next = proposal.to_string();
                    let mut range = previous;
                    advance(ui, &galley, &mut next, &mut range, event);
                    if next.as_str() == proposal.as_ref() {
                        return false;
                    }
                    (next, range)
                }
                _ => return true,
            };
            if !accept(&next, range) {
                return false;
            }
            // Queue the synthetic shortcut only for an accepted SetValue.
            // A veto must leave the actual selection and history untouched.
            #[cfg(feature = "accesskit")]
            if select_all {
                filtered.push(accesskit::select_all());
                valid_selection = true;
            }
            proposal = Cow::Owned(next);
            cursor = range;
            true
        };
        let mut events = events.into_iter();
        while let Some(mut event) = events.next() {
            // Neither an AltGr fallback nor an app's Ctrl+Alt shortcut may
            // delete text. Restore only unpaired presses in their old slots.
            if altgr_edit_key(&event) {
                let printable =
                    matches!(events.as_slice().first(), Some(Event::Text(s)) if !s.is_empty());
                app_shortcuts.push(!printable);
                continue;
            }
            if keep(&mut event, &mut filtered) {
                filtered.push(event);
            }
        }
        clears_text = !text.is_empty() && proposal.is_empty();
        // A menu or change handler can replace the model or selection
        // before the deferred mark is painted. Bind it to the accepted
        // edits now so a reused editor id cannot inherit a stale candidate.
        if deferred_mark && !rules.password {
            let key = mark_key(ui.ctx(), id);
            ui.data_mut(|data| {
                if let Some(mut mark) = data.remove_temp::<Mark>(key) {
                    mark.base = Some((proposal.into_owned(), cursor));
                    data.insert_temp(key, mark);
                }
            });
        }
    }
    // A vetoed or empty transformed insertion leaves history untouched.
    let paste = (clipboard && filtered.iter().any(|e| matches!(e, Event::Paste(_))))
        .then(|| before_paste(&state, text));
    let mut original = ui.input_mut(|i| std::mem::replace(&mut i.events, filtered));
    let mut app_shortcuts = app_shortcuts.into_iter();
    original.retain(|event| {
        #[cfg(feature = "accesskit")]
        if accesskit::targeted(id, event) {
            return false;
        }
        if altgr_edit_key(event) {
            return app_shortcuts.next().unwrap_or(false);
        }
        if editor_event(event) || (ime && candidate_key(event)) {
            return false;
        }
        if rules.read_only {
            return true;
        }
        !matches!(event,
            Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
            if modifiers.is_none() || (!rules.single && *modifiers == Modifiers::SHIFT)
        )
    });
    Some(Batch {
        original,
        submit,
        clears_text,
        paste,
    })
}

fn history_action(event: &Event) -> Option<bool> {
    let Event::Key {
        key,
        modifiers,
        pressed: true,
        ..
    } = event
    else {
        return None;
    };
    if modifiers.ctrl && modifiers.alt {
        return None;
    }
    match key {
        Key::Y if modifiers.matches_logically(Modifiers::COMMAND) => Some(true),
        Key::Z if modifiers.matches_logically(Modifiers::SHIFT | Modifiers::COMMAND) => Some(true),
        Key::Z if modifiers.matches_logically(Modifiers::COMMAND) => Some(false),
        _ => None,
    }
}

// Track selection changes and erasures that precede an insertion in the same
// input batch. TextEdit remains responsible for making the actual edits.
fn advance(ui: &Ui, galley: &Galley, text: &mut String, cursor: &mut CCursorRange, event: &Event) {
    let Event::Key { key, modifiers, .. } = event else {
        return;
    };
    if *key == Key::Delete && modifiers.shift && ui.ctx().os() == egui::os::OperatingSystem::Windows
    {
        return;
    }
    let by_word = modifiers.alt || modifiers.ctrl;
    let mut text = Buffer(text);
    let mut next = match key {
        Key::Backspace if modifiers.mac_cmd => text.delete_paragraph_before_cursor(galley, cursor),
        Key::Delete if modifiers.mac_cmd => text.delete_paragraph_after_cursor(galley, cursor),
        Key::Backspace | Key::Delete if !cursor.is_empty() => text.delete_selected(cursor),
        Key::Backspace if by_word => text.delete_previous_word(cursor.primary),
        Key::Delete if by_word => text.delete_next_word(cursor.primary),
        Key::Backspace => text.delete_previous_char(cursor.primary),
        Key::Delete => text.delete_next_char(cursor.primary),
        Key::H if modifiers.ctrl => text.delete_previous_char(cursor.primary),
        Key::K if modifiers.ctrl => text.delete_paragraph_after_cursor(galley, cursor),
        Key::U if modifiers.ctrl => text.delete_paragraph_before_cursor(galley, cursor),
        Key::W if modifiers.ctrl && !cursor.is_empty() => text.delete_selected(cursor),
        Key::W if modifiers.ctrl => text.delete_previous_word(cursor.primary),
        _ => return,
    };
    if *key == Key::Delete {
        next.prefer_next_row = true;
    }
    *cursor = CCursorRange::one(next);
}

#[cfg(test)]
mod tests;
