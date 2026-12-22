//! Which processes have a window the user can see and close.

use std::collections::HashSet;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

/// Top-level windows that would show up in Alt+Tab, with the process that owns each.
pub fn visible() -> Vec<(HWND, u32)> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(out as *mut Vec<(HWND, u32)>);
            let tool = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
            if IsWindowVisible(h) == 0 || tool || !GetWindow(h, GW_OWNER).is_null() || GetWindowTextLengthW(h) == 0 {
                return 1;
            }
            // Suspended store apps keep a "visible" window that is cloaked. 14 = DWMWA_CLOAKED
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(h, 14, (&raw mut cloaked).cast(), 4);
            if cloaked == 0 {
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                out.push((h, pid));
            }
            1
        }
    }
    let mut out: Vec<(HWND, u32)> = vec![];
    unsafe { EnumWindows(Some(each), &raw mut out as LPARAM) };
    out
}

pub fn with_visible_window() -> HashSet<u32> {
    visible().into_iter().map(|w| w.1).collect()
}

/// "Show animations in Windows" under Settings > Accessibility.
pub fn animations() -> bool {
    let mut on: BOOL = 1;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0
}
