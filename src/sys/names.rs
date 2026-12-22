//! What a program calls itself, from the version information in its file.

use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};

use super::{from_wide, wide};

pub fn read(path: &str) -> Option<String> {
    unsafe {
        let w = wide(path);
        let n = GetFileVersionInfoSizeW(w.as_ptr(), std::ptr::null_mut());
        if n == 0 || n > 1 << 20 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, n, buf.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let get = |key: &str| -> Option<&[u16]> {
            let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
            let ok = VerQueryValueW(buf.as_ptr().cast(), wide(key).as_ptr(), &mut p, &mut len);
            (ok != 0 && len > 0 && !p.is_null()).then(|| std::slice::from_raw_parts(p as *const u16, len as usize))
        };
        // Language and character set of the first block of texts. The length is in bytes here.
        let l = get(r"\VarFileInfo\Translation")?;
        let text = get(&format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", l[0], *l.as_ptr().add(1)))?;
        clean(&from_wide(text))
    }
}

/// Many programs leave the template text in place, or write a sentence.
fn clean(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches(".exe").trim();
    let n = s.chars().count();
    let dull = ["application", "todo", "electron", "launcher", "host process", "setup", "software", "client"];
    let low = s.to_lowercase();
    ((3..=32).contains(&n) && !dull.contains(&low.as_str()) && !low.starts_with("todo")).then(|| s.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_names_and_drops_filler() {
        assert_eq!(clean("Microsoft Teams ").as_deref(), Some("Microsoft Teams"));
        assert_eq!(clean("TODO: <File description>"), None);
        assert_eq!(clean("Electron"), None);
        assert_eq!(clean("A very long sentence about what this program does"), None);
    }

    #[test]
    fn reads_a_program_that_is_always_there() {
        assert!(read(r"C:\Windows\explorer.exe").is_some());
        assert_eq!(read(r"C:\no\such\file.exe"), None);
    }
}
