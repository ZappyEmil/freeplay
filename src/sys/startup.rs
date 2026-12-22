//! Programs that start with Windows. Reads the same lists Task Manager shows for desktop apps.

use std::collections::BTreeSet;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::*;

use super::{from_wide, wide};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\";

/// Every (name, data) pair under a key.
fn values(root: HKEY, path: &str) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    unsafe {
        let mut k: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(root, wide(path).as_ptr(), 0, KEY_READ, &mut k) != ERROR_SUCCESS {
            return out;
        }
        for i in 0..500 {
            let (mut name, mut nl) = ([0u16; 512], 512u32);
            let (mut data, mut dl) = ([0u8; 4096], 4096u32);
            let r = RegEnumValueW(k, i, name.as_mut_ptr(), &mut nl, std::ptr::null(), std::ptr::null_mut(), data.as_mut_ptr(), &mut dl);
            if r == 259 {
                break; // ERROR_NO_MORE_ITEMS
            }
            if r == ERROR_SUCCESS {
                out.push((from_wide(&name), data[..dl as usize].to_vec()));
            }
        }
        RegCloseKey(k);
    }
    out
}

/// The program in a command line, in lower case: `"C:\A\b.exe" -x` -> `c:\a\b.exe`.
pub fn program(cmd: &str) -> Option<String> {
    let low = cmd.trim().to_lowercase();
    let p = match low.strip_prefix('"') {
        Some(r) => r.split('"').next()?,
        None => &low[..low.find(".exe")? + 4],
    };
    p.ends_with(".exe").then(|| p.to_string())
}

/// Windows marks a disabled entry with an odd first byte.
fn enabled(flags: &[(String, Vec<u8>)], name: &str) -> bool {
    flags.iter().find(|f| f.0.eq_ignore_ascii_case(name)).is_none_or(|f| f.1.first().is_none_or(|b| b & 1 == 0))
}

/// Paths in lower case. Store apps keep their own list, which is not covered.
pub fn programs() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (root, path, list) in [
        (HKEY_CURRENT_USER, RUN, "Run"),
        (HKEY_LOCAL_MACHINE, RUN, "Run"),
        (HKEY_LOCAL_MACHINE, RUN32, "Run32"),
    ] {
        let flags = values(root, &format!("{APPROVED}{list}"));
        for (name, data) in values(root, path) {
            let text: Vec<u16> = data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            if enabled(&flags, &name)
                && let Some(p) = program(&from_wide(&text))
            {
                out.insert(p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_program_in_a_command_line() {
        assert_eq!(program(r#""C:\Program Files\A\b.exe" --tray"#).as_deref(), Some(r"c:\program files\a\b.exe"));
        assert_eq!(program(r"C:\Riot Games\R.exe --launch").as_deref(), Some(r"c:\riot games\r.exe"));
        assert_eq!(program("rundll32 x"), None);
        assert_eq!(program(""), None);
    }

    #[test]
    fn respects_what_the_user_turned_off() {
        let f = [("A".to_string(), vec![3u8, 0]), ("B".to_string(), vec![2u8, 0])];
        assert!(!enabled(&f, "a") && enabled(&f, "B") && enabled(&f, "C"));
    }
}
