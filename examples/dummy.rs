//! A window that holds on to memory and does nothing else. For trying out "ask to close" and the
//! automatic measuring without touching a real app or a real game.
//!
//! `cargo run --example dummy -- <MB of RAM> [no]`   With `no` it refuses to close the first time.
#![windows_subsystem = "windows"]

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static LEFT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    use std::sync::atomic::Ordering::Relaxed;
    unsafe {
        match m {
            WM_CLOSE if LEFT.load(Relaxed) > 0 => {
                LEFT.fetch_sub(1, Relaxed);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mb: usize = a.first().and_then(|s| s.parse().ok()).unwrap_or(300);
    if a.get(1).is_some_and(|s| s == "no") {
        LEFT.store(1, std::sync::atomic::Ordering::Relaxed);
    }
    // Every page gets its own content, so Windows cannot share or compress it away.
    let mut hold = vec![0u8; mb << 20];
    for (i, p) in hold.chunks_mut(4096).enumerate() {
        for (k, b) in p.iter_mut().enumerate() {
            *b = (i.wrapping_mul(2654435761) >> (k % 24)) as u8 ^ k as u8;
        }
    }
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let class = w("FreeplayDummy");
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&c);
        CreateWindowExW(
            WS_EX_NOACTIVATE, class.as_ptr(), w("Freeplay dummy").as_ptr(), WS_OVERLAPPEDWINDOW, 40, 40, 320, 120,
            std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null(),
        );
        let h = FindWindowW(class.as_ptr(), std::ptr::null());
        ShowWindow(h, SW_SHOWNOACTIVATE);
        let mut m = std::mem::zeroed();
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }
    std::hint::black_box(&hold);
}
