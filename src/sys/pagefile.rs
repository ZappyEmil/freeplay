//! How much further Windows can raise the commit limit.
//!
//! The commit limit is RAM plus page files, but a page file managed by Windows grows on demand, up
//! to three times RAM or 4 GB, whichever is larger, and at most an eighth of the volume. Treating
//! today's limit as a wall would report shortages that never happen.
//! <https://learn.microsoft.com/troubleshoot/windows-client/performance/introduction-to-the-page-file>

use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RegGetValueW};

use super::{Volume, wide};

const KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";

fn list(value: &str) -> Vec<String> {
    let (mut buf, mut len) = (vec![0u16; 2048], 4096u32);
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, wide(KEY).as_ptr(), wide(value).as_ptr(), RRF_RT_REG_MULTI_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len)
    };
    if r != 0 {
        return vec![];
    }
    buf.truncate(len as usize / 2);
    buf.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

pub fn room(ram: u64, volumes: &[Volume]) -> u64 {
    // Existing files are listed as \??\C:\pagefile.sys
    let existing: Vec<(char, u64)> = list("ExistingPageFiles")
        .iter()
        .filter_map(|p| {
            let p = p.trim_start_matches(r"\??\");
            let len = std::fs::symlink_metadata(p).map_or(0, |m| m.len());
            Some((p.chars().next()?.to_ascii_uppercase(), len))
        })
        .collect();
    grow(&list("PagingFiles"), &existing, ram, volumes)
}

pub fn grow(settings: &[String], existing: &[(char, u64)], ram: u64, volumes: &[Volume]) -> u64 {
    let managed = |v: &Volume| (3 * ram).max(4 << 30).min(v.total / 8);
    let mut sum = 0;
    for (letter, now) in existing {
        let Some(v) = volumes.iter().find(|v| v.letter == *letter) else { continue };
        let max = settings.iter().find_map(|s| {
            let first = s.chars().next()?.to_ascii_uppercase();
            if first != '?' && first != *letter {
                return None;
            }
            // "C:\pagefile.sys 1024 8192" in MB. Missing or zero means Windows decides.
            let max: u64 = s.split_whitespace().nth(2).and_then(|x| x.parse().ok()).unwrap_or(0);
            Some(if max == 0 { managed(v) } else { max << 20 })
        });
        // Never plan on the last gigabytes of a disk.
        sum += max.unwrap_or(0).saturating_sub(*now).min(v.free.saturating_sub(5 << 30));
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: u64 = 1 << 30;

    fn vol(letter: char, total: u64, free: u64) -> Volume {
        Volume { letter, total: total * G, free: free * G, ..Default::default() }
    }

    #[test]
    fn managed_files_grow_within_ram_volume_and_free_space() {
        let v = [vol('C', 240, 25), vol('E', 890, 240)];
        let auto = [r"?:\pagefile.sys".to_string()];
        assert_eq!(grow(&auto, &[('E', 24 * G)], 32 * G, &v), 72 * G);
        assert_eq!(grow(&auto, &[('C', 8 * G)], 32 * G, &v), 20 * G, "limited by free space");
        assert_eq!(grow(&[r"C:\pagefile.sys 0 0".into()], &[('C', 8 * G)], 32 * G, &[vol('C', 80, 70)]), 2 * G, "limited to an eighth");
    }

    #[test]
    fn fixed_files_stop_at_their_maximum() {
        let v = [vol('C', 240, 100)];
        assert_eq!(grow(&[r"C:\pagefile.sys 1024 8192".into()], &[('C', 4 * G)], 32 * G, &v), 4 * G);
        assert_eq!(grow(&[], &[], 32 * G, &v), 0);
    }
}
