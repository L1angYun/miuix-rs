// SPDX-License-Identifier: GPL-3.0-only
//! UI Automation client confined to one MTA thread and one owned HWND.

use super::{APPLIED, BAD, FOCUS, FOCUSED, INVOKE, Owner, READY};
use std::{
    process, thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::{
        Accessibility::{
            CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement,
            IUIAutomationInvokePattern, TreeScope_Descendants, UIA_ButtonControlTypeId,
            UIA_InvokePatternId,
        },
        WindowsAndMessaging::{GetWindowThreadProcessId, IsWindowVisible},
    },
};
use windows::core::Interface;

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: constructed only after successful CoInitializeEx on this
        // worker. All COM objects are local and dropped before this guard.
        unsafe { CoUninitialize() }
    }
}

struct Buttons {
    apply: IUIAutomationElement,
    focus: IUIAutomationElement,
}

fn own_hidden_window(hwnd: HWND) -> Result<()> {
    let mut pid = 0;
    // SAFETY: both Win32 calls accept an HWND by value and the output
    // pointer is valid for the duration of GetWindowThreadProcessId.
    unsafe {
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 || pid != process::id() {
            return Err("The fixture no longer owns its window".into());
        }
        if IsWindowVisible(hwnd).as_bool() {
            return Err("The fixture became visible".into());
        }
    }
    Ok(())
}

pub(super) fn owned_nodes(uia: &IUIAutomation, owner: &Owner) -> Result<Vec<IUIAutomationElement>> {
    let hwnd = HWND(owner.hwnd as _);
    own_hidden_window(hwnd)?;
    // SAFETY: all interfaces stay on this MTA. Always start from the
    // first paint's exact HWND. Never ask for desktop or global focus.
    unsafe {
        let root = uia.ElementFromHandle(hwnd)?;
        if root.CurrentProcessId()? as u32 != process::id()
            || root.CurrentNativeWindowHandle()? != hwnd
        {
            return Err("UIA returned a different root window".into());
        }
        let children = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
        let mut nodes = Vec::new();
        for i in 0..children.Length()? {
            let node = children.GetElement(i)?;
            if node.CurrentProcessId()? as u32 != process::id() {
                continue;
            }
            let child_hwnd = node.CurrentNativeWindowHandle()?;
            if child_hwnd.is_invalid() || child_hwnd == hwnd {
                nodes.push(node);
            }
        }
        Ok(nodes)
    }
}

fn find(uia: &IUIAutomation, owner: &Owner, expected: &str) -> Result<Buttons> {
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut last_state = "no provider yet";
    loop {
        // SAFETY: only our MTA's verified virtual descendants are read.
        unsafe {
            let mut apply = None;
            let mut focus = None;
            let mut state = None;
            for node in owned_nodes(uia, owner)? {
                if node.CurrentControlType()? != UIA_ButtonControlTypeId {
                    continue;
                }
                let name = node.CurrentName()?.to_string();
                match name.as_str() {
                    INVOKE | FOCUS => {
                        if !node.CurrentIsEnabled()?.as_bool()
                            || !node.CurrentIsKeyboardFocusable()?.as_bool()
                            // UIA SetFocus grants native keyboard focus to
                            // the target, which the provider reports back.
                            || node.CurrentHasKeyboardFocus()?.as_bool()
                                != (expected == FOCUSED && name == FOCUS)
                        {
                            return Err(
                                format!("Incorrect enabled or focus state for {name}").into()
                            );
                        }
                        let slot = if name == INVOKE {
                            &mut apply
                        } else {
                            &mut focus
                        };
                        if slot.replace(node).is_some() {
                            return Err(format!("Duplicate {name}").into());
                        }
                    }
                    READY | APPLIED | FOCUSED | BAD => {
                        if node.CurrentIsEnabled()?.as_bool() || state.is_some() {
                            return Err("Expected one disabled state indicator".into());
                        }
                        state = Some(match name.as_str() {
                            READY => READY,
                            APPLIED => APPLIED,
                            FOCUSED => FOCUSED,
                            _ => return Err("Misrouted action or unexpected click count".into()),
                        });
                    }
                    _ => {}
                }
            }
            if let Some(label) = state {
                last_state = label;
            }
            if let (Some(apply), Some(focus), Some(label)) = (apply, focus, state)
                && label == expected
            {
                let rect = apply.CurrentBoundingRectangle()?;
                let width = rect.right - rect.left;
                // UIA returns integer screen edges for a floating-point rect.
                if rect.bottom <= rect.top || (width - owner.button_width_px).abs() > 1 {
                    return Err(format!(
                        "UIA width {width}, expected {} px",
                        owner.button_width_px
                    )
                    .into());
                }
                return Ok(Buttons { apply, focus });
            }
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "Timed out waiting for '{expected}', last observed '{last_state}'"
            )
            .into());
        }
        thread::sleep(Duration::from_millis(40));
    }
}

pub(super) fn probe(owner: Owner) -> Result<bool> {
    // SAFETY: this is a fresh non-UI thread. Apartment outlives uia and
    // every interface returned by find. No interface crosses threads.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let _apartment = Apartment;
    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }?;
    // UIA's control pattern methods perform SetFocus on the target by
    // default. Turn that off so Invoke and value changes never activate
    // the hidden windows before the explicit focus check.
    let automation: IUIAutomation2 = uia.cast()?;
    unsafe { automation.SetAutoSetFocus(false)? };
    let before = find(&uia, &owner, READY)?;
    println!("UIA_NAMES_OK");
    // SAFETY: find checked the process, window and button identities.
    // The worker never requests an egui repaint or injects synthetic input.
    unsafe {
        let pattern: IUIAutomationInvokePattern =
            before.apply.GetCurrentPatternAs(UIA_InvokePatternId)?;
        pattern.Invoke()?;
    }
    let applied = find(&uia, &owner, APPLIED)?;
    println!("UIA_INVOKE_OK");
    // SAFETY: only the second Miuix button under this same HWND receives
    // SetFocus. UIA grants native keyboard focus; the provider routes the
    // focus action to egui's logical focus owner without showing the window.
    unsafe { applied.focus.SetFocus()? };
    find(&uia, &owner, FOCUSED)?;
    println!("UIA_LOGICAL_FOCUS_OK");
    super::edits::probe(&uia, &owner)
}
