//! Reads the copy windows of Windows itself: what is copied, from where, to where
//! (copyhare-docs: core/integrations/windows/explorer-paste.md).

use super::paste_rules::{file_name, quoted};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_InvokePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextW, PostMessageW, WM_CLOSE};
use windows::core::BSTR;

/// Element names inside the Windows copy window; they are not translated.
pub(super) const TARGET_LABEL: &str = "LocLabel1";
pub(super) const HEADING: &str = "headerText";
/// The Windows copy window between folders of the PC, and its parts.
pub(super) const DRIVE_COPY_WINDOW: &str = "OperationStatusWindow";
pub(super) const DRIVE_COPY_TITLE: &str = "eltStartText";
pub(super) const DRIVE_COPY_FROM: &str = "eltFirstLocation";
pub(super) const DRIVE_COPY_TO: &str = "eltSecondLocation";
pub(super) const DRIVE_COPY_CANCEL: &str = "eltCancelButton";
/// There while Windows asks about files that exist already.
pub(super) const DRIVE_COPY_QUESTION: &str = "eltConflictInterruptDescription";
pub(super) const DRIVE_COPY_SECOND: &str = "eltTile2";

pub(super) struct CopyWindow {
    pub(super) title: String,
    pub(super) target: String,
    pub(super) heading: String,
}

/// What a Windows copy window says; nothing for other dialogs, or while it is still filling in.
pub(super) fn read_copy_window(window: HWND) -> Option<CopyWindow> {
    // SAFETY: plain COM calls and a bounded text buffer.
    unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()?;
        let root = automation.ElementFromHandle(window).ok()?;
        let label = |id: &str| element_name(&automation, &root, id);
        let target = quoted(&label(TARGET_LABEL)?)?.to_string();
        let heading = label(HEADING).unwrap_or_default();
        let mut title = [0u16; 200];
        let length = GetWindowTextW(window, &mut title) as usize;
        Some(CopyWindow {
            title: String::from_utf16_lossy(&title[..length]),
            target,
            heading,
        })
    }
}

/// The Windows copy window between folders of the PC, with a single copy in it.
pub(super) struct DriveCopy {
    /// "Copying 4,041 items from".
    pub(super) title: String,
    pub(super) from: String,
    pub(super) to: String,
    /// What Windows asks about files that are there already, while it waits for the answer.
    pub(super) question: Option<String>,
    /// Its Cancel button; a question has none.
    pub(super) cancel: Option<IUIAutomationElement>,
}

impl DriveCopy {
    /// Nothing while the window is still filling in, or when it shows several copies.
    pub(super) fn read(window: HWND) -> Option<Self> {
        // SAFETY: plain COM calls on this thread, where COM is ready.
        unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()?;
            let root = automation.ElementFromHandle(window).ok()?;
            if element(&automation, &root, DRIVE_COPY_SECOND).is_some() {
                return None;
            }
            let label = |id: &str| {
                element_name(&automation, &root, id)
                    .map(|text| text.trim().to_string())
                    .filter(|text| !text.is_empty())
            };
            let question = element_name(&automation, &root, DRIVE_COPY_QUESTION);
            let cancel = element(&automation, &root, DRIVE_COPY_CANCEL);
            if question.is_none() && cancel.is_none() {
                return None;
            }
            Some(Self {
                title: label(DRIVE_COPY_TITLE)?,
                from: label(DRIVE_COPY_FROM)?,
                to: label(DRIVE_COPY_TO)?,
                question,
                cancel,
            })
        }
    }

    pub(super) fn cancel(&self, window: HWND) -> bool {
        // SAFETY: presses the button read from the window, or closes it as its X does.
        unsafe {
            let Some(button) = &self.cancel else {
                return PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok();
            };
            button
                .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .and_then(|button| button.Invoke())
                .is_ok()
        }
    }
}

/// The name of what has the keyboard, such as a folder in Explorer's tree.
pub(super) fn focused_name() -> Option<String> {
    // SAFETY: plain COM calls on this thread, where COM is ready.
    unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()?;
        let element = automation.GetFocusedElement().ok()?;
        Some(element.CurrentName().ok()?.to_string())
    }
}

/// The name Explorer shows for a folder: "Data (D:)", or a translated "Desktop".
pub(super) fn shown_name(path: &str) -> String {
    use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_DISPLAYNAME, SHGetFileInfoW};
    let folder = if path.ends_with(':') {
        format!("{path}\\")
    } else {
        path.to_string()
    };
    let wide: Vec<u16> = folder.encode_utf16().chain(Some(0)).collect();
    let mut info = SHFILEINFOW::default();
    // SAFETY: the path ends in NUL and the size of `info` is passed with it.
    let found = unsafe {
        SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_DISPLAYNAME,
        )
    };
    if found == 0 {
        return file_name(path).to_string();
    }
    let name = info.szDisplayName;
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    String::from_utf16_lossy(&name[..end])
}

/// # Safety
/// COM must be ready on this thread.
pub(super) unsafe fn element_name(
    automation: &IUIAutomation,
    root: &IUIAutomationElement,
    id: &str,
) -> Option<String> {
    // SAFETY: plain COM calls on live interfaces; the caller has COM ready.
    unsafe {
        let element = element(automation, root, id)?;
        Some(element.CurrentName().ok()?.to_string())
    }
}

/// # Safety
/// COM must be ready on this thread.
pub(super) unsafe fn element(
    automation: &IUIAutomation,
    root: &IUIAutomationElement,
    id: &str,
) -> Option<IUIAutomationElement> {
    // SAFETY: plain COM calls on live interfaces; the caller has COM ready.
    unsafe {
        let by_id = automation
            .CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from(id)))
            .ok()?;
        root.FindFirst(TreeScope_Descendants, &by_id).ok()
    }
}
