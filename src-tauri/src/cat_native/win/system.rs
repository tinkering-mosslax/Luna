//! What she asks Windows: screens, windows to sit on, icons, light or dark, full-screen games.
use super::*;

/// A 32-bit top-down drawing surface for `dc` (null on failure).
pub(super) unsafe fn dib32(dc: HDC, w: i32, h: i32) -> (HBITMAP, *mut core::ffi::c_void) {
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..std::mem::zeroed()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    (bmp, bits)
}

/// Luna's typeface (Manrope, SIL Open Font License; see fonts/Manrope-OFL.txt), made
/// available to this process only (for the rare text Windows draws for her).
pub(super) static MANROPE: &[u8] = include_bytes!("../../../fonts/LunaManrope.ttf");

pub(super) fn load_fonts() {
    use windows_sys::Win32::Graphics::Gdi::AddFontMemResourceEx;
    let n = 0u32;
    unsafe { AddFontMemResourceEx(MANROPE.as_ptr() as *const _, MANROPE.len() as u32, std::ptr::null(), &n) };
}

/// A bubble's own icon (its site's, its app's, its kind's), redrawn in her line style:
/// white marks on clear. The same in her menu and in Settings.
pub fn glyph_of(b: &ShortcutBubble) -> Option<Image> {
    match (&b.picture, &b.exe) {
        (Some(pic), _) => glyph_of_png(&std::fs::read(pic).ok()?),
        (None, Some(exe)) => app_icon(exe).map(|(px, w, h)| (themed_glyph(&px, w, h), w, h)),
        _ => None,
    }
}

/// A picture (PNG bytes) in her line style, as `glyph_of` draws a bubble's.
pub fn glyph_of_png(bytes: &[u8]) -> Option<Image> {
    let (px, w, h) = decode_rgba(bytes)?;
    Some((themed_glyph(&px, w, h), w, h))
}

/// The icon Windows shows for a program, as straight RGBA (64 px).
pub(super) fn app_icon(exe: &std::path::Path) -> Option<Image> {
    use windows_sys::Win32::Graphics::Gdi::{GetDIBits, GetObjectW, BITMAP};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};
    let path = wide(&exe.to_string_lossy());
    let mut buf = [0u16; 260];
    let n = path.len().min(259);
    buf[..n].copy_from_slice(&path[..n]);
    unsafe {
        let mut icon: HICON = std::ptr::null_mut();
        let is_shortcut = exe.extension().map(|x| x.eq_ignore_ascii_case("lnk") || x.eq_ignore_ascii_case("url")).unwrap_or(false);
        // a shortcut: the icon it names (without the arrow Windows draws over shortcuts)
        let own = if is_shortcut { crate::widgets::lnk_icon(exe) } else { None };
        if let Some((file, index)) = own.filter(|(f, _)| !f.extension().map(|x| x.eq_ignore_ascii_case("lnk")).unwrap_or(false)) {
            let w = wide(&file.to_string_lossy());
            let mut b2 = [0u16; 260];
            let n2 = w.len().min(259);
            b2[..n2].copy_from_slice(&w[..n2]);
            let got = PrivateExtractIconsW(b2.as_ptr(), index, 64, 64, &mut icon, std::ptr::null_mut(), 1, 0);
            if got == 0 || got == u32::MAX {
                icon = std::ptr::null_mut();
            }
        }
        if !icon.is_null() {
            // got it from the shortcut's own icon file
        } else if is_shortcut {
            // a Start-menu app: ask the shell for the icon Explorer shows for it
            use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
            let mut info: SHFILEINFOW = std::mem::zeroed();
            let ok = SHGetFileInfoW(buf.as_ptr(), 0, &mut info, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
            if ok == 0 || info.hIcon.is_null() {
                return None;
            }
            icon = info.hIcon;
        } else {
            let got = PrivateExtractIconsW(buf.as_ptr(), 0, 64, 64, &mut icon, std::ptr::null_mut(), 1, 0);
            if got == 0 || got == u32::MAX || icon.is_null() {
                return None;
            }
        }
        let mut info: ICONINFO = std::mem::zeroed();
        let mut out = None;
        if GetIconInfo(icon, &mut info) != 0 && !info.hbmColor.is_null() {
            let mut bm: BITMAP = std::mem::zeroed();
            GetObjectW(info.hbmColor as HGDIOBJ, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut BITMAP as *mut _);
            let (w, h) = (bm.bmWidth.max(0) as usize, bm.bmHeight.max(0) as usize);
            if w > 0 && h > 0 {
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                let mut px = vec![0u32; w * h];
                let dc = GetDC(std::ptr::null_mut());
                let lines = GetDIBits(dc, info.hbmColor, 0, h as u32, px.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
                ReleaseDC(std::ptr::null_mut(), dc);
                if lines > 0 {
                    let has_alpha = px.iter().any(|p| p >> 24 != 0);
                    let rgba: Vec<[u8; 4]> = px
                        .iter()
                        .map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, if has_alpha { (p >> 24) as u8 } else { 255 }])
                        .collect();
                    out = Some((rgba, w, h));
                }
            }
        }
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor as HGDIOBJ);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask as HGDIOBJ);
        }
        DestroyIcon(icon);
        out
    }
}

/// Windows' app theme (Settings > Personalisation > Colours).
pub(super) fn theme_is_dark() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|v| v == 0)
        .unwrap_or(false)
}

pub(super) fn monitor_area(mon: HMONITOR) -> Area {
    unsafe {
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let r = mi.rcWork;
        Area { x: r.left as f64, y: r.top as f64, w: (r.right - r.left) as f64, h: (r.bottom - r.top) as f64 }
    }
}

/// Seconds since the last keyboard or mouse input anywhere.
pub fn user_idle_secs() -> f64 {
    unsafe {
        let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut li) == 0 {
            return 0.0;
        }
        GetTickCount().wrapping_sub(li.dwTime) as f64 / 1000.0
    }
}

pub(super) fn notification_state() -> Option<i32> {
    let mut state = 0;
    (unsafe { SHQueryUserNotificationState(&mut state) } == 0).then_some(state)
}

/// Only speech uses presentation mode. Moving the sprite requires exclusive fullscreen.
pub fn quiet_mode() -> bool {
    matches!(notification_state(), Some(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE))
}

/// A game or a full-screen video fills one of the screens, in front or behind another window
/// (it goes on drawing there). A window with a title bar, however large, isn't one; nor are
/// the desktop and the see-through layers other programs keep over everything.
#[cfg(feature = "local-build")]
pub fn screen_filled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GWL_STYLE, WS_CAPTION};
    unsafe extern "system" fn look(hwnd: HWND, found: isize) -> i32 {
        const OVERLAY: u32 = WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0
            || GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & OVERLAY != 0 { return 1; }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
        let mut rect = RECT::default();
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(hwnd, &mut rect) == 0 { return 1; }
        let r = info.rcMonitor;
        if rect.left > r.left + 2 || rect.top > r.top + 2 || rect.right < r.right - 2 || rect.bottom < r.bottom - 2 { return 1; }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as _, &mut cloaked as *mut u32 as *mut _, 4);
        let mut class = [0u16; 16];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        if cloaked != 0 || matches!(String::from_utf16_lossy(&class[..n]).as_str(), "Progman" | "WorkerW") { return 1; }
        *(found as *mut bool) = true;
        0
    }
    let mut found = false;
    unsafe { EnumWindows(Some(look), &mut found as *mut bool as isize) };
    found
}

pub(super) fn exclusive_display(foreground: HWND) -> Option<Area> {
    if foreground.is_null() { return None; }
    unsafe {
        let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
        let mut rect = RECT::default();
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(foreground, &mut rect) == 0 { return None; }
        // The shell indication is global. Attribute it only to a foreground window
        // that covers its monitor, not a launcher or a small system overlay.
        let r = info.rcMonitor;
        if rect.left > r.left + 2 || rect.top > r.top + 2 || rect.right < r.right - 2 || rect.bottom < r.bottom - 2 { return None; }
        // (asked last: it's a question to the shell, and hardly any window covers the screen)
        if notification_state() != Some(QUNS_RUNNING_D3D_FULL_SCREEN) { return None; }
        let a = info.rcWork;
        Some(Area { x: a.left as f64, y: a.top as f64, w: (a.right - a.left) as f64, h: (a.bottom - a.top) as f64 })
    }
}

/// The visible top edge of a window, if Luna may sit on it.
pub(super) fn window_surface(hwnd: HWND) -> Option<Surface> {
    unsafe {
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
            return None;
        }
        let mut cloaked: u32 = 0;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut u32 as *mut _, 4);
        if cloaked != 0 {
            return None;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "LunaCat") {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32) != 0 {
            return None;
        }
        if r.right - r.left < 120 || r.bottom - r.top < 60 {
            return None;
        }
        Some(Surface { id: hwnd as isize, left: r.left as f64, top: r.top as f64, right: r.right as f64 })
    }
}

/// Work areas of all monitors.
pub(super) fn all_screens() -> ([Area; MAX_SCREENS], usize) {
    pub(super) unsafe extern "system" fn each(mon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows_sys::core::BOOL {
        let list = &mut *(data as *mut Vec<Area>);
        if list.len() < MAX_SCREENS {
            list.push(monitor_area(mon));
        }
        1
    }
    let mut list: Vec<Area> = Vec::new();
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut list as *mut Vec<Area> as LPARAM) };
    let mut out = [Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; MAX_SCREENS];
    for (i, a) in list.iter().enumerate() {
        out[i] = *a;
    }
    (out, list.len())
}

pub(super) fn monitor_at(x: f64, y: f64) -> HMONITOR {
    unsafe { MonitorFromPoint(POINT { x: x as i32 + 10, y: y as i32 + 10 }, MONITOR_DEFAULTTONEAREST) }
}
