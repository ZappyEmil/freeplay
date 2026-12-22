//! Program icons, read from the exe the same way Explorer does.

use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Shell::SHDefExtractIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

use super::wide;

/// Square RGBA pixels, not premultiplied.
pub fn read(path: &str, size: usize) -> Option<Vec<u8>> {
    unsafe {
        let mut icon = std::ptr::null_mut();
        if SHDefExtractIconW(wide(path).as_ptr(), 0, 0, &mut icon, std::ptr::null_mut(), size as u32) != 0 || icon.is_null() {
            return None;
        }
        let mut info: ICONINFO = std::mem::zeroed();
        let ok = GetIconInfo(icon, &mut info);
        DestroyIcon(icon);
        if ok == 0 {
            return None;
        }
        let mut px = vec![0u8; size * size * 4];
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let dc = GetDC(std::ptr::null_mut());
        let rows = GetDIBits(dc, info.hbmColor, 0, size as u32, px.as_mut_ptr().cast(), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(std::ptr::null_mut(), dc);
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        if rows as usize != size {
            return None;
        }
        // Windows gives BGRA. Very old icons have no alpha at all and would vanish.
        let alpha = px.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            if !alpha {
                p[3] = 255;
            }
        }
        Some(px)
    }
}
