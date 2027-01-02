// SPDX-License-Identifier: GPL-3.0-only
//! One lazy AccessKit registration per HWND. The owner and popup share a
//! single egui context, so only the presented surface may route UIA input.

mod modal;

use super::{AppEvent, EventLoopProxy, Message, Repaint, Window};
use egui::{
    Context, Event, RawInput,
    accesskit::{ActionRequest, Node, NodeId, Role, Tree, TreeUpdate},
};
use miuix_ime_win32::Accessibility;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

type Proxy = EventLoopProxy<Message<AppEvent>>;

#[derive(Default)]
struct Wake {
    proxy: OnceLock<Proxy>,
    pending: AtomicBool,
}

impl Wake {
    // May run inside WM_GETOBJECT or from another thread under a COM lock.
    // No synchronous Tauri calls, native queries or egui context access.
    fn post(&self) {
        if !self.pending.swap(true, Ordering::AcqRel)
            && let Some(proxy) = self.proxy.get()
        {
            let _ = proxy.send_event(Message::Task(Box::new(|| {})));
        }
    }

    fn take(&self) -> bool {
        self.pending.load(Ordering::Acquire) && self.pending.swap(false, Ordering::AcqRel)
    }
}

// Wry requires Send plugins. Native registrations and queued UIA events
// must stay on the HWND thread. The lifetime token also prevents a delayed
// task from addressing a replacement window that reused an HWND or label.
struct Local {
    adapter: Accessibility,
    pending: Option<TreeUpdate>,
    parents: HashMap<NodeId, NodeId>,
}

thread_local! {
    static WINDOWS: RefCell<HashMap<usize, Local>> = RefCell::default();
}

struct Endpoint(Arc<()>);

impl Endpoint {
    fn attach(window: &Window, wake: &Arc<Wake>) -> Option<Self> {
        let hwnd = window.hwnd().ok()?.0 as isize;
        let wake = Arc::downgrade(wake);
        let adapter = Accessibility::attach(hwnd, move || {
            if let Some(wake) = wake.upgrade() {
                wake.post();
            }
        })?;
        let endpoint = Self(Arc::new(()));
        WINDOWS.with_borrow_mut(|all| {
            all.insert(
                endpoint.key(),
                Local {
                    adapter,
                    pending: None,
                    parents: HashMap::new(),
                },
            );
        });
        Some(endpoint)
    }

    fn key(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    fn poll(&self) -> Option<Vec<ActionRequest>> {
        WINDOWS.with_borrow(|all| {
            let adapter = &all.get(&self.key())?.adapter;
            adapter.active().then(|| adapter.take_actions())
        })
    }

    fn submit(&self, proxy: &Proxy, tree: TreeUpdate) {
        let key = self.key();
        // egui emits complete trees. Coalesce pending submissions without
        // losing changes when two render passes precede the next Wry task.
        let first = WINDOWS.with_borrow_mut(|all| {
            all.get_mut(&key)
                .is_some_and(|local| local.pending.replace(tree).is_none())
        });
        if !first {
            return;
        }
        let alive = Arc::downgrade(&self.0);
        // Wry holds its plugins mutex around on_event. Message::Task runs
        // after that lock is released. Release the TLS borrow before raise:
        // notification can synchronously re-enter the HWND procedure.
        let _ = proxy.send_event(Message::Task(Box::new(move || {
            let Some(_alive) = alive.upgrade() else {
                return;
            };
            let events = WINDOWS.with_borrow_mut(|all| {
                let local = all.get_mut(&key)?;
                let tree = local.pending.take()?;
                // consumer 0.28 removes the previous parent's entire subtree,
                // including any IDs re-used under another parent. In that
                // case detach the previous children before attaching the new
                // tree. Compare against actual submissions, not coalesced frames.
                let reset = if modal::reparented(&mut local.parents, &tree) {
                    local.adapter.update(empty_window())
                } else {
                    None
                };
                Some([reset, local.adapter.update(tree)])
            });
            for events in events.into_iter().flatten().flatten() {
                events.raise();
            }
        })));
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        // Stop on the event thread before Wry releases its last window.
        // Drop the adapter outside the RefCell borrow, including setup errors.
        let local = WINDOWS.try_with(|all| all.borrow_mut().remove(&self.key()));
        drop(local);
    }
}

struct Presentation {
    provider: usize,
    popup: bool,
}

#[derive(Default)]
pub(super) struct Bridge {
    wake: Arc<Wake>,
    windows: [Option<Endpoint>; 2],
    active: [bool; 2],
    needs_clear: [bool; 2],
    presented: Option<Presentation>,
    nodes: [HashSet<NodeId>; 2],
    disabled: HashSet<NodeId>,
    actions: Vec<Event>,
}

impl Bridge {
    pub fn new(owner: &Window, popup: &Window, smoke: bool) -> Self {
        let mut bridge = Self::default();
        if !smoke {
            bridge.windows = [owner, popup].map(|window| Endpoint::attach(window, &bridge.wake));
        }
        bridge
    }

    pub fn connect(&self, proxy: &Proxy) {
        // Any activation between first show and plugin installation is
        // already pending and will be picked up by the initial paint.
        let _ = self.wake.proxy.set(proxy.clone());
    }

    fn set_active(&mut self, ctx: &Context, active: [bool; 2]) {
        let old = std::mem::replace(&mut self.active, active);
        if old == [false; 2] && active != old {
            ctx.enable_accesskit();
        } else if active == [false; 2] && old != active {
            ctx.disable_accesskit();
        }
        for (side, enabled) in active.into_iter().enumerate() {
            if enabled && !old[side] {
                self.needs_clear[side] = true;
            }
        }
    }

    pub fn drain(&mut self, ctx: &Context, repaint: &mut Repaint) {
        if !self.wake.take() {
            return;
        }
        let requests = self
            .windows
            .each_ref()
            .map(|w| w.as_ref().and_then(Endpoint::poll));
        self.set_active(ctx, requests.each_ref().map(Option::is_some));
        for (side, actions) in requests.into_iter().enumerate() {
            if let Some(actions) = actions {
                self.receive(side, actions);
            }
        }
        // A pending GPU retry may predate activation or a requested action.
        // Preserve its atlas deltas but draw new UI before publishing.
        repaint.invalidate_layout();
        repaint.request(Instant::now(), false);
    }

    fn receive(&mut self, side: usize, requests: Vec<ActionRequest>) {
        if let Some(frame) = &self.presented
            && frame.provider == side
        {
            let ids = &self.nodes[usize::from(frame.popup)];
            let disabled = &self.disabled;
            self.actions.extend(
                requests
                    .into_iter()
                    .filter(|action| {
                        ids.contains(&action.target) && !disabled.contains(&action.target)
                    })
                    .map(Event::AccessKitActionRequest),
            );
        }
    }

    pub fn input(&mut self, raw: &mut RawInput, popup: bool) {
        if self.actions.is_empty() {
            return;
        }
        if self
            .presented
            .as_ref()
            .is_some_and(|frame| frame.popup == popup)
        {
            raw.events.append(&mut self.actions);
        } else {
            self.actions.clear();
        }
    }

    fn submit(&self, side: usize, tree: TreeUpdate) {
        if let (Some(window), Some(proxy)) = (&self.windows[side], self.wake.proxy.get()) {
            window.submit(proxy, tree);
        }
    }

    fn blank(&mut self, side: usize) {
        if std::mem::take(&mut self.needs_clear[side]) && self.active[side] {
            self.submit(side, empty_window());
        }
    }

    pub fn presented(&mut self, ctx: &Context, popup: bool, requested: bool, mut tree: TreeUpdate) {
        // A UIA client can stay attached to the owner without requesting
        // WM_GETOBJECT from the popup (including hidden prewarming). Both
        // surfaces have the same client origin and size. Hand off exactly
        // once when a client activates the popup's own provider.
        let provider = usize::from(popup && self.active[1]);
        self.blank(1 - provider);
        self.presented = self.active[provider].then_some(Presentation { provider, popup });
        if !self.active[provider] {
            return;
        }
        let top = ctx.memory(|m| m.top_modal_layer().map(|layer| NodeId(layer.id.value())));
        // An HWND retained solely for pointer capture already displays
        // the owner page. Hiding those IDs would leave an empty window.
        let blocked = (popup && requested).then_some(&self.nodes[0]);
        let ids = prepare_tree(&mut tree, blocked, top);
        self.nodes[usize::from(popup)] = ids;
        self.disabled.clear();
        self.disabled.extend(
            tree.nodes
                .iter()
                .filter_map(|(id, node)| node.is_disabled().then_some(*id)),
        );
        self.submit(provider, tree);
        self.needs_clear[provider] = true;
    }

    pub fn suspend(&mut self) {
        self.actions.clear();
        self.presented = None;
        self.blank(0);
        self.blank(1);
    }

    pub fn remove_dialog(&mut self, ctx: &Context) {
        self.windows[1] = None;
        self.set_active(ctx, [self.active[0], false]);
        self.nodes[1].clear();
        if self.presented.as_ref().is_some_and(|frame| frame.popup) {
            self.blank(0);
            self.actions.clear();
            self.presented = None;
        }
    }

    pub fn stop(&mut self, ctx: &Context) {
        self.windows = [None, None];
        self.set_active(ctx, [false; 2]);
        self.actions.clear();
        self.presented = None;
    }
}

fn empty_window() -> TreeUpdate {
    let root = NodeId(egui::accesskit_root_id().value());
    TreeUpdate {
        nodes: vec![(root, Node::new(Role::Window))],
        tree: Some(Tree::new(root)),
        focus: root,
    }
}

// egui reports the remembered focus even if the corresponding widget
// disappeared this pass. AccessKit requires a live focus and a connected
// tree. Keep child order and the root transform (already in client pixels).
fn prepare_tree(
    tree: &mut TreeUpdate,
    blocked: Option<&HashSet<NodeId>>,
    top: Option<NodeId>,
) -> HashSet<NodeId> {
    let indices: HashMap<_, _> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(index, (id, _))| (*id, index))
        .collect();
    let Some(root) = tree
        .tree
        .as_ref()
        .map(|t| t.root)
        .filter(|id| indices.contains_key(id))
    else {
        *tree = empty_window();
        return HashSet::new();
    };
    let scope = modal::isolate(tree, &indices, root, top, blocked.is_some());
    // Only unmarked legacy overlays need the previous owner's ID list.
    let blocked = blocked.filter(|_| scope.is_none());
    let mut seen = HashSet::with_capacity(indices.len());
    seen.insert(root);
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let node = &tree.nodes[indices[&id]].1;
        let start = stack.len();
        for &child in node.children() {
            if indices
                .get(&child)
                .is_some_and(|&index| !tree.nodes[index].1.is_hidden())
                && !blocked.is_some_and(|ids| ids.contains(&child))
                && seen.insert(child)
            {
                stack.push(child);
            }
        }
        if stack.len() - start != node.children().len() {
            tree.nodes[indices[&id]]
                .1
                .set_children(stack[start..].to_vec());
        }
    }
    if tree.focus == root || !seen.contains(&tree.focus) {
        tree.focus = scope.unwrap_or(root);
    }
    if seen.len() != tree.nodes.len() {
        tree.nodes.retain(|(id, _)| seen.contains(id));
        for (_, node) in &mut tree.nodes {
            modal::strip_external_references(node, &seen);
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel,
        accesskit::{Action, Affine},
    };

    fn request(target: NodeId, action: Action) -> ActionRequest {
        ActionRequest {
            target,
            action,
            data: None,
        }
    }

    #[test]
    fn activation_routes_the_actual_egui_button_once_and_preserves_root_scale() {
        let ctx = Context::default();
        ctx.set_pixels_per_point(1.5);
        let mut bridge = Bridge::default();
        let frame = |input| {
            let mut clicks = 0;
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    clicks += usize::from(ui.button("Apply").clicked());
                });
            });
            (out.platform_output.accesskit_update, clicks)
        };
        assert!(frame(RawInput::default()).0.is_none());
        bridge.set_active(&ctx, [true, false]);
        let mut tree = frame(RawInput::default()).0.unwrap();
        let root = tree.tree.as_ref().unwrap().root;
        prepare_tree(&mut tree, None, None);
        let root_node = &tree.nodes.iter().find(|(id, _)| *id == root).unwrap().1;
        assert_eq!(root_node.transform(), Some(&Affine::scale(1.5)));
        let button = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Button && node.label() == Some("Apply"))
            .unwrap()
            .0;
        bridge.presented(&ctx, false, false, tree);
        bridge.receive(
            0,
            vec![
                request(button, Action::Focus),
                request(button, Action::Click),
            ],
        );
        let mut raw = RawInput::default();
        bridge.input(&mut raw, false);
        let (tree, clicks) = frame(raw);
        assert_eq!(clicks, 1);
        assert_eq!(tree.unwrap().focus, button);
        let mut raw = RawInput::default();
        bridge.input(&mut raw, false);
        assert_eq!(frame(raw).1, 0);
        bridge.stop(&ctx);
        assert!(frame(RawInput::default()).0.is_none());
    }

    fn fixture(ids: &[NodeId]) -> TreeUpdate {
        let mut tree = empty_window();
        tree.nodes[0].1.set_children(ids.to_vec());
        tree.nodes
            .extend(ids.iter().map(|id| (*id, Node::new(Role::Button))));
        tree
    }

    #[test]
    fn first_activation_keeps_only_the_visible_top_modal_even_with_reused_owner_ids() {
        let [background, hidden, lower, top, close] = [1, 2, 3, 4, 5].map(NodeId);
        let mut tree = fixture(&[background, hidden, lower, top, close]);
        let root = tree.focus;
        tree.nodes[0].1.set_children([background, top, hidden]);
        tree.nodes[0].1.set_transform(Affine::scale(1.75));
        tree.nodes[2].1.set_hidden();
        tree.nodes[2].1.set_children([lower]);
        for index in [3, 4] {
            tree.nodes[index].1.set_role(Role::Dialog);
            tree.nodes[index].1.set_modal();
        }
        tree.nodes[4].1.set_children([close]);
        tree.nodes[5].1.set_controls([background, top]);
        tree.nodes[5].1.set_labelled_by([background]);
        tree.focus = background;
        tree.nodes.reverse();
        // A stale hint behind a hidden group cannot override the live modal.
        let ids = prepare_tree(&mut tree, Some(&HashSet::from([close])), Some(lower));
        assert_eq!(ids, HashSet::from([root, top, close]));
        assert_eq!(tree.focus, top);
        let window = &tree.nodes.last().unwrap().1;
        assert_eq!(window.children(), &[top]);
        assert_eq!(window.transform(), Some(&Affine::scale(1.75)));
        assert_eq!(tree.nodes[0].1.controls(), &[top]);
        assert!(tree.nodes[0].1.labelled_by().is_empty());
    }

    #[test]
    fn only_the_current_provider_can_invoke_and_disabled_exit_actions_are_ignored() {
        let [owner, modal, button] = [1, 2, 3].map(NodeId);
        let frame = |closing| {
            let mut tree = fixture(&[owner, modal, button]);
            tree.nodes[0].1.set_children([owner, modal]);
            tree.nodes[2].1.set_role(Role::Dialog);
            tree.nodes[2].1.set_modal();
            tree.nodes[2].1.set_children([button]);
            if closing {
                tree.nodes[2].1.set_disabled();
                tree.nodes[3].1.set_hidden();
            }
            tree
        };
        let ctx = Context::default();
        let mut bridge = Bridge::default();
        bridge.set_active(&ctx, [true, false]);
        // Activate for the first time with the popup already open.
        bridge.presented(&ctx, true, true, frame(false));
        assert!(!bridge.nodes[1].contains(&owner));
        assert!(bridge.nodes[1].contains(&button));
        bridge.set_active(&ctx, [true, true]);
        bridge.presented(&ctx, true, true, frame(false));
        assert!(!bridge.needs_clear[0]);
        bridge.receive(0, vec![request(button, Action::Click)]);
        bridge.receive(1, vec![request(button, Action::Click)]);
        let mut raw = RawInput::default();
        bridge.input(&mut raw, true);
        assert_eq!(raw.events.len(), 1);
        bridge.presented(&ctx, true, true, frame(true));
        bridge.receive(
            1,
            vec![
                request(modal, Action::Focus),
                request(button, Action::Click),
            ],
        );
        assert!(bridge.actions.is_empty());
    }

    #[test]
    fn a_non_modal_pane_keeps_its_siblings_but_a_window_menu_hides_them_until_exit() {
        let [pane, menu, item] = [1, 2, 3].map(NodeId);
        let mut tree = fixture(&[pane, menu, item]);
        let root = tree.focus;
        tree.nodes[0].1.set_children([pane, menu]);
        tree.nodes[1].1.set_role(Role::Dialog);
        tree.nodes[2].1.set_role(Role::Menu);
        tree.nodes[2].1.set_children([item]);
        tree.focus = item;
        assert!(prepare_tree(&mut tree, None, None).contains(&pane));
        let empty = HashSet::new();
        assert_eq!(
            prepare_tree(&mut tree, Some(&empty), None),
            HashSet::from([root, menu, item])
        );
        assert_eq!(tree.focus, item);
        tree.nodes[1].1.set_hidden();
        assert_eq!(
            prepare_tree(&mut tree, Some(&empty), None),
            HashSet::from([root])
        );
        assert_eq!(tree.focus, root);
    }

    #[test]
    fn changing_parent_requires_a_reset_but_reordering_does_not() {
        let [panel, button] = [1, 2].map(NodeId);
        let mut tree = fixture(&[panel, button]);
        let mut parents = HashMap::new();
        assert!(!modal::reparented(&mut parents, &tree));
        tree.nodes[0].1.set_children([button, panel]);
        assert!(!modal::reparented(&mut parents, &tree));
        tree.nodes[0].1.set_children([panel]);
        tree.nodes[1].1.set_children([button]);
        assert!(modal::reparented(&mut parents, &tree));
        assert!(!modal::reparented(&mut parents, &tree));
    }

    #[test]
    fn a_popup_retained_only_for_pointer_capture_exposes_the_returned_page() {
        let [opener, close] = [1, 2].map(NodeId);
        let ctx = Context::default();
        let mut bridge = Bridge::default();
        bridge.set_active(&ctx, [true, true]);
        bridge.presented(&ctx, false, false, fixture(&[opener]));
        bridge.presented(&ctx, true, true, fixture(&[opener, close]));
        assert!(!bridge.nodes[1].contains(&opener));
        bridge.presented(&ctx, true, false, fixture(&[opener]));
        assert!(bridge.nodes[1].contains(&opener));
        assert!(!bridge.nodes[1].contains(&close));
    }

    #[test]
    fn invoking_dismiss_through_the_owner_closes_the_real_dialog_and_returns_focus() {
        for window in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut bridge = Bridge::default();
            bridge.set_active(&ctx, [true, false]);
            let mut open = false;
            let frame = |raw: RawInput, open: &mut bool| {
                let mut raw = raw;
                raw.screen_rect = Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420., 800.),
                ));
                let out = ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        if ui.button("Open").clicked() {
                            *open = true;
                        }
                    });
                    miuix::Dialog::new("Confirm")
                        .window(window)
                        .show_open(ctx, open, |ui| {
                            ui.label("Body");
                        });
                });
                (
                    miuix::take_window_popup(&ctx),
                    out.platform_output.accesskit_update.unwrap(),
                )
            };
            let button = |tree: &TreeUpdate, label: &str| {
                tree.nodes
                    .iter()
                    .find(|(_, n)| n.role() == Role::Button && n.label() == Some(label))
                    .unwrap()
                    .0
            };
            let (_, tree) = frame(RawInput::default(), &mut open);
            let opener = button(&tree, "Open");
            bridge.presented(&ctx, false, false, tree);
            bridge.receive(
                0,
                vec![
                    request(opener, Action::Focus),
                    request(opener, Action::Click),
                ],
            );
            let mut raw = RawInput::default();
            bridge.input(&mut raw, false);
            let (popup, tree) = frame(raw, &mut open);
            assert!(open);
            bridge.presented(&ctx, popup, popup, tree);
            let (popup, tree) = frame(RawInput::default(), &mut open);
            assert_eq!(popup, window);
            let dismiss = button(&tree, "Dismiss");
            bridge.presented(&ctx, popup, popup, tree);
            bridge.receive(
                0,
                vec![
                    request(opener, Action::Click),
                    request(dismiss, Action::Click),
                ],
            );
            let mut raw = RawInput::default();
            bridge.input(&mut raw, popup);
            assert!(
                matches!(raw.events.as_slice(), [Event::AccessKitActionRequest(a)] if a.target == dismiss)
            );
            let (popup, tree) = frame(raw, &mut open);
            assert!(!open);
            bridge.presented(&ctx, popup, popup, tree);
            let (popup, mut tree) = frame(RawInput::default(), &mut open);
            assert!(!popup);
            prepare_tree(&mut tree, None, None);
            assert_eq!(tree.focus, opener);
        }
    }

    #[test]
    fn disconnected_nodes_duplicate_edges_and_disappearing_focus_are_repaired() {
        let [first, second, orphan, missing] = [1, 2, 3, 4].map(NodeId);
        let mut tree = fixture(&[first, second, orphan]);
        let root = tree.focus;
        tree.focus = orphan;
        tree.nodes[0]
            .1
            .set_children(vec![first, missing, first, second]);
        tree.nodes[1].1.set_children(vec![root, second]);
        let ids = prepare_tree(&mut tree, None, None);
        assert_eq!(ids, HashSet::from([root, first, second]));
        assert_eq!(tree.focus, root);
        assert_eq!(tree.nodes.len(), 3);
        assert_eq!(tree.nodes[0].1.children(), &[first, second]);
        assert!(tree.nodes[1].1.children().is_empty());
    }

    #[test]
    fn a_dialog_blocks_owner_requests_and_suspension_discards_pending_input() {
        let [owner, popup] = [1, 2].map(NodeId);
        let mut bridge = Bridge::default();
        let ctx = Context::default();
        bridge.set_active(&ctx, [true, true]);
        bridge.presented(&ctx, false, false, fixture(&[owner]));
        bridge.presented(&ctx, true, true, fixture(&[owner, popup]));
        bridge.receive(0, vec![request(owner, Action::Click)]);
        bridge.receive(
            1,
            vec![request(owner, Action::Click), request(popup, Action::Focus)],
        );
        let mut raw = RawInput::default();
        bridge.input(&mut raw, true);
        assert!(matches!(raw.events.as_slice(),
            [Event::AccessKitActionRequest(req)] if req.target == popup
        ));
        bridge.receive(1, vec![request(popup, Action::Click)]);
        bridge.suspend();
        bridge.remove_dialog(&ctx);
        bridge.presented(&ctx, false, false, fixture(&[owner]));
        let mut raw = RawInput::default();
        bridge.input(&mut raw, false);
        assert!(raw.events.is_empty());
        assert_eq!(bridge.active, [true, false]);
    }

    #[test]
    fn idle_is_quiet_and_activation_invalidates_an_old_gpu_retry_once() {
        let mut bridge = Bridge::default();
        let ctx = Context::default();
        let mut repaint = Repaint::default();
        bridge.drain(&ctx, &mut repaint);
        assert!(repaint.next.is_none());
        repaint.timed_out(Instant::now(), (egui::FullOutput::default(), false), None);
        bridge.wake.post();
        bridge.wake.post();
        bridge.drain(&ctx, &mut repaint);
        assert!(repaint.pending.unwrap().stale);
        let mut idle = Repaint::default();
        bridge.drain(&ctx, &mut idle);
        assert!(idle.next.is_none());
    }
}
