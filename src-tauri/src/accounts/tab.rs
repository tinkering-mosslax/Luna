//! Closes the browser tab you signed in with. A page may only close a tab that a page opened, and
//! Luna opened this one from outside, so she presses its close button through Windows' interface for
//! assistive tools. Its title has a one-time name in it, so it can't be any other tab. If anything
//! isn't as expected (a browser without such a button, say) the tab stays, and says you can close it.
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowTextW, IsWindowVisible};

/// How long its title and its close button may take to appear.
const PATIENCE: Duration = Duration::from_secs(5);

pub(super) fn close_soon(title: String) {
    std::thread::spawn(move || {
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() { return; }
        let until = Instant::now() + PATIENCE;
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
            // (the tab in front names its window; if you went to another one meanwhile, it's left alone)
            let Some(window) = window(&title) else { continue };
            if unsafe { press_close(window, &title) }.unwrap_or(false) { break; }
        }
        unsafe { CoUninitialize() };
    });
}

fn window(title: &str) -> Option<HWND> {
    let mut at = std::ptr::null_mut();
    for _ in 0..5000 {
        at = unsafe { FindWindowExW(std::ptr::null_mut(), at, std::ptr::null(), std::ptr::null()) };
        if at.is_null() { return None; }
        if unsafe { IsWindowVisible(at) } == 0 { continue; }
        let mut text = [0u16; 512];
        let n = unsafe { GetWindowTextW(at, text.as_mut_ptr(), text.len() as i32) }.max(0) as usize;
        if String::from_utf16_lossy(&text[..n]).contains(title) { return Some(HWND(at)); }
    }
    None
}

/// True: pressed. Only if there's exactly one such tab, with exactly one button on it.
unsafe fn press_close(window: HWND, title: &str) -> Result<bool> {
    let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let all = |of: &IUIAutomationElement, kind: UIA_CONTROLTYPE_ID| -> Result<Vec<IUIAutomationElement>> {
        let found = of.FindAll(TreeScope_Descendants, &ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0))?)?;
        (0..found.Length()?).map(|i| found.GetElement(i)).collect()
    };
    let mut tabs = all(&ui.ElementFromHandle(window)?, UIA_TabItemControlTypeId)?;
    tabs.retain(|tab| tab.CurrentName().is_ok_and(|name| name.to_string().contains(title)));
    let [tab] = &tabs[..] else { return Ok(false) };
    let buttons = all(tab, UIA_ButtonControlTypeId)?;
    let [button] = &buttons[..] else { return Ok(false) };
    button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()?;
    Ok(true)
}
