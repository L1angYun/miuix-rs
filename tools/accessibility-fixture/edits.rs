// SPDX-License-Identifier: GPL-3.0-only
//! Synthetic edits in the fixture only. No keyboard, clipboard or focus injection.

use super::{
    Owner,
    client::{Result, owned_nodes},
};
use miuix_tauri::{
    egui,
    miuix::{
        Button, SecureTextField, SecureTextFieldPreference, TextFieldPreference,
        TextObfuscationMode,
    },
};
use std::{
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, E_NOINTERFACE, E_NOTIMPL},
        UI::Accessibility::{
            IUIAutomation, IUIAutomationElement, IUIAutomationElement6, IUIAutomationTextPattern,
            IUIAutomationValuePattern, UIA_ButtonControlTypeId, UIA_E_NOTSUPPORTED,
            UIA_EditControlTypeId, UIA_TextPatternId, UIA_ValuePatternId,
        },
    },
    core::{BSTR, Interface},
};

const NAMES: [&str; 3] = ["Miuix plain", "Miuix masked", "Miuix visible preference"];
const BOX_OLD: &str = "z9-Stub";
const BOX_NEW: &str = "k7-Stub-New";
const PREF_OLD: &str = "p3-Mock";
const PREF_NEW: &str = "s5-Mock-Edit";
const INITIAL: &str = "Miuix initial fields";
const STATES: [&str; 4] = [
    "Miuix transformed",
    "Miuix box changed",
    "Miuix preference changed",
    "Miuix both changed",
];
const INVALID: &str = "Miuix misrouted edit";

pub(super) struct Fixture {
    plain: String,
    masked: String,
    visible: String,
}

impl Fixture {
    pub(super) fn new() -> Self {
        Self {
            plain: "old".into(),
            masked: BOX_OLD.into(),
            visible: PREF_OLD.into(),
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        ui.add(
            TextFieldPreference::new(NAMES[0], &mut self.plain)
                .id(egui::Id::new(NAMES[0]))
                .input_transformation(str::to_uppercase),
        );
        ui.add(
            SecureTextField::new(&mut self.masked)
                .id(egui::Id::new(NAMES[1]))
                .label(NAMES[1])
                .text_obfuscation_mode(TextObfuscationMode::Hidden),
        );
        ui.add(
            SecureTextFieldPreference::new(NAMES[2], &mut self.visible)
                .id(egui::Id::new(NAMES[2]))
                .text_obfuscation_mode(TextObfuscationMode::Visible),
        );
        // UIA SetValue returning success only means its request was queued.
        // Confirm the application's actual model through a fixed label, even
        // if UIA suppresses every password read on this Windows version.
        let state = match (
            self.plain.as_str(),
            self.masked.as_str(),
            self.visible.as_str(),
        ) {
            ("old", BOX_OLD, PREF_OLD) => INITIAL,
            ("EDITED", BOX_OLD, PREF_OLD) => STATES[0],
            ("EDITED", BOX_NEW, PREF_OLD) => STATES[1],
            ("EDITED", BOX_OLD, PREF_NEW) => STATES[2],
            ("EDITED", BOX_NEW, PREF_NEW) => STATES[3],
            _ => INVALID,
        };
        ui.add(Button::new(state).width(280.).enabled(false));
    }
}

type Editors = [IUIAutomationElement; 3];

fn wait(uia: &IUIAutomation, owner: &Owner, expected: &str) -> Result<Editors> {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let mut fields = [None, None, None];
        let mut confirmed = false;
        for node in owned_nodes(uia, owner)? {
            // SAFETY: same MTA, process and hidden root checked on each poll.
            unsafe {
                let name = node.CurrentName()?.to_string();
                if [BOX_OLD, BOX_NEW, PREF_OLD, PREF_NEW]
                    .iter()
                    .any(|&s| name.contains(s))
                {
                    println!("UIA_PROTECTED_OUTPUT_INVALID");
                    return Err("Unexpected editor metadata".into());
                }
                if name == INVALID {
                    println!("UIA_EDIT_MODEL_INVALID");
                    return Err("Unexpected editor model".into());
                }
                let kind = node.CurrentControlType()?;
                if kind == UIA_ButtonControlTypeId && name == expected {
                    if confirmed || node.CurrentIsEnabled()?.as_bool() {
                        return Err("Invalid editor state indicator".into());
                    }
                    confirmed = true;
                } else if kind == UIA_EditControlTypeId {
                    let index = NAMES
                        .iter()
                        .position(|&s| s == name.as_str())
                        .ok_or("Unexpected editor")?;
                    if node.CurrentIsPassword()?.as_bool() != (index != 0)
                        || !node.CurrentIsEnabled()?.as_bool()
                        || fields[index].replace(node).is_some()
                    {
                        return Err("Incorrect editor type or state".into());
                    }
                }
            }
        }
        if confirmed && let [Some(plain), Some(masked), Some(visible)] = fields {
            return Ok([plain, masked, visible]);
        }
        if Instant::now() >= deadline {
            println!("UIA_EDIT_CONFIRMATION_TIMEOUT");
            return Err("No UIA confirmation of the requested model state".into());
        }
        thread::sleep(Duration::from_millis(40));
    }
}

// Only explicit denial, unsupported methods, and missing COM interfaces
// count as unobservable. The windows crate maps S_OK + a null interface
// pointer to Error::empty() (code zero). Do not allow that for operations.
fn optional<T>(result: windows::core::Result<T>, interface: bool) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e)
            if e.code() == E_ACCESSDENIED
                || e.code() == E_NOTIMPL
                || e.code().0 as u32 == UIA_E_NOTSUPPORTED
                || (interface && (e.code() == E_NOINTERFACE || e.code().0 == 0)) =>
        {
            Ok(None)
        }
        Err(_) => Err("Unexpected UIA failure".into()),
    }
}

fn masked(value: Option<BSTR>, source: &str) -> Result<bool> {
    let Some(value) = value.filter(|s| !s.is_empty()) else {
        return Ok(false);
    };
    if value.len() != source.chars().count() || !value.iter().all(|&c| c == 0x2022) {
        println!("UIA_PROTECTED_OUTPUT_INVALID");
        return Err("Invalid password mask".into());
    }
    Ok(true)
}

struct Coverage {
    description: bool,
    value: bool,
    text: bool,
    write: bool,
}

impl Coverage {
    fn new() -> Self {
        Self {
            description: true,
            value: true,
            text: true,
            write: false,
        }
    }

    fn check(&mut self, node: &IUIAutomationElement, source: &str) -> Result<()> {
        // SAFETY: wait verified the password edit under the owned root.
        // Read both channels independently, including when one is denied.
        unsafe {
            if !node.CurrentHelpText()?.is_empty() {
                println!("UIA_PROTECTED_OUTPUT_INVALID");
                return Err("Unexpected editor hint".into());
            }
            let description = match optional(node.cast::<IUIAutomationElement6>(), true)? {
                Some(element) => optional(element.CurrentFullDescription(), false)?,
                None => None,
            };
            self.description &= description.is_some();
            if description.is_some_and(|s| !s.is_empty()) {
                println!("UIA_PROTECTED_OUTPUT_INVALID");
                return Err("Unexpected editor description".into());
            }
            let value = match pattern(node)? {
                Some(p) => optional(p.CurrentValue(), false)?,
                None => None,
            };
            self.value &= masked(value, source)?;
            let text = match optional(
                node.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId),
                true,
            )? {
                Some(p) => match optional(p.DocumentRange(), true)? {
                    Some(range) => optional(range.GetText(-1), false)?,
                    None => None,
                },
                None => None,
            };
            self.text &= masked(text, source)?;
        }
        Ok(())
    }

    fn report(&self, field: &'static str) -> bool {
        let mut complete = true;
        for (name, observed) in [
            ("DESCRIPTION", self.description),
            ("VALUE_MASK", self.value),
            ("TEXT_MASK", self.text),
            ("SET_VALUE", self.write),
        ] {
            let status = if observed { "OK" } else { "UNOBSERVABLE" };
            println!("UIA_{field}_{name}_{status}");
            complete &= observed;
        }
        complete
    }
}

fn pattern(node: &IUIAutomationElement) -> Result<Option<IUIAutomationValuePattern>> {
    // SAFETY: only called for edits from wait on this worker's MTA.
    unsafe {
        let pattern = optional(
            node.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId),
            true,
        )?;
        if let Some(p) = &pattern
            && p.CurrentIsReadOnly()?.as_bool()
        {
            return Err("Writable fixture editor reported as read-only".into());
        }
        Ok(pattern)
    }
}

fn plain(node: &IUIAutomationElement, expected: &str) -> Result<IUIAutomationValuePattern> {
    let value = pattern(node)?.ok_or("Missing ordinary ValuePattern")?;
    // SAFETY: same verified editor and worker as pattern. Establish that
    // this provider can actually return ordinary, unmasked document text.
    unsafe {
        let text = node.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)?;
        if value.CurrentValue()?.to_string() != expected
            || text.DocumentRange()?.GetText(-1)?.to_string() != expected
        {
            return Err("Unexpected ordinary editor content".into());
        }
    }
    Ok(value)
}

pub(super) fn probe(uia: &IUIAutomation, owner: &Owner) -> Result<bool> {
    let mut coverage = [Coverage::new(), Coverage::new()];
    let mut fields = wait(uia, owner, INITIAL)?;
    // SAFETY: wait verified each editable field under the owned root.
    if [&fields[0], &fields[1], &fields[2]]
        .iter()
        .any(|field| {
            unsafe { field.CurrentHasKeyboardFocus() }
                .map(|focused| focused.as_bool())
                .unwrap_or(true)
        })
    {
        return Err("An editor took focus before SetValue".into());
    }
    println!("UIA_EDIT_ROLES_OK");
    coverage[0].check(&fields[1], BOX_OLD)?;
    coverage[1].check(&fields[2], PREF_OLD)?;
    // SAFETY: all interfaces originate in wait on this worker. BSTRs live
    // through each synchronous call. The ordinary field is a positive
    // control; absence or failure of its ValuePattern is a test failure.
    unsafe {
        plain(&fields[0], "old")?.SetValue(&BSTR::from("edited"))?;
        fields = wait(uia, owner, STATES[0])?;
        plain(&fields[0], "EDITED")?;
        println!("UIA_PLAIN_SET_VALUE_OK");
        let mut state = 0_usize;
        for (index, input) in [BOX_NEW, PREF_NEW].into_iter().enumerate() {
            if let Some(p) = pattern(&fields[index + 1])?
                && optional(p.SetValue(&BSTR::from(input)), false)?.is_some()
            {
                state |= 1 << index;
                fields = wait(uia, owner, STATES[state])?;
                coverage[index].write = true;
            }
            coverage[0].check(&fields[1], if state & 1 != 0 { BOX_NEW } else { BOX_OLD })?;
            coverage[1].check(&fields[2], if state & 2 != 0 { PREF_NEW } else { PREF_OLD })?;
        }
    }
    let first = coverage[0].report("BOX");
    let second = coverage[1].report("PREFERENCE");
    Ok(first && second)
}
