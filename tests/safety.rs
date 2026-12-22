//! Reads the source and the lock file, so a promise in the README cannot be broken by accident.

use std::path::{Path, PathBuf};

fn sources(d: &Path, v: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, v);
        } else if p.extension().is_some_and(|x| x == "rs") {
            v.push(p);
        }
    }
}

/// File name from `src` and the code without tests and comments.
fn code() -> Vec<(String, String)> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut v = vec![];
    sources(&src, &mut v);
    assert!(v.len() > 20, "found the source");
    v.into_iter()
        .map(|p| {
            let s = std::fs::read_to_string(&p).unwrap();
            let s = s.split("#[cfg(test)]").next().unwrap();
            let s: String = s.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| format!("{l}\n")).collect();
            (p.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/"), s)
        })
        .collect()
}

fn only_in(words: &[&str], files: &[&str]) {
    for (f, s) in code() {
        for w in words {
            assert!(!s.contains(w) || files.contains(&f.as_str()), "{w} is used in {f}");
        }
    }
}

#[test]
fn only_one_file_reaches_outside() {
    only_in(&["PostMessage", "SendMessage", "WM_CLOSE", "ShellExecute", "IFileOperation", "DeleteItem"], &["act.rs"]);
}

#[test]
fn only_one_file_writes_and_only_to_its_own_folder() {
    only_in(&["fs::write", "fs::remove", "fs::rename", "create_dir", "File::create", "OpenOptions", "fs::copy"], &["store.rs", "main.rs"]);
    let main = code().into_iter().find(|c| c.0 == "main.rs").unwrap().1;
    // `--measure <file>` writes to the file the user names, and nothing else.
    assert_eq!(main.matches("fs::").count(), 1, "{main}");
}

#[test]
fn never_forces_empties_or_reconfigures() {
    only_in(
        &[
            "TerminateProcess", "NtTerminate", "EmptyWorkingSet", "SetProcessWorkingSetSize", "NtSetSystemInformation", "SetSystemFileCacheSize",
            "RegSetValue", "RegSetKeyValue", "RegDeleteKey", "RegDeleteValue", "RegCreateKey", "ChangeServiceConfig", "ControlService", "OpenSCManager",
            "PowerSetActiveScheme", "SetPriorityClass", "AdjustTokenPrivileges", "runas", "SHEmptyRecycleBin", "WriteProcessMemory", "CreateRemoteThread",
            "SetWindowsHookEx", "Command::new", "TerminateThread", "DeleteFileW", "RemoveDirectory",
        ],
        &[],
    );
}

#[test]
fn asks_windows_only_to_look_at_other_programs() {
    for (f, s) in code() {
        for (i, _) in s.match_indices("OpenProcess(") {
            let call = &s[i..(i + 80).min(s.len())];
            assert!(call.contains("PROCESS_QUERY_LIMITED_INFORMATION"), "{f}: {call}");
        }
        assert!(!s.contains("PROCESS_ALL_ACCESS") && !s.contains("PROCESS_TERMINATE") && !s.contains("PROCESS_VM_"), "{f}");
    }
}

#[test]
fn has_no_way_to_the_network() {
    only_in(&["std::net", "TcpStream", "UdpSocket", "WinHttp", "WinInet", "InternetOpen", "URLDownload", "WSAStartup"], &[]);
    // The lock file also lists what other systems would need, so cargo is asked what Windows gets.
    let out = std::process::Command::new(env!("CARGO"))
        .args(["tree", "--offline", "--locked", "-e", "normal", "--prefix", "none"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    let tree = String::from_utf8_lossy(&out.stdout);
    assert!(tree.contains("egui-winit"), "{}", String::from_utf8_lossy(&out.stderr));
    let toml = include_str!("../Cargo.toml");
    for p in ["reqwest", "ureq", "hyper", "curl", "rustls", "native-tls", "openssl", "tokio", "socket2", "isahc", "webbrowser", "sentry"] {
        assert!(!tree.lines().any(|l| l.starts_with(&format!("{p} "))), "{p} came in as a dependency");
    }
    assert!(!toml.contains("Win32_Network") && !toml.contains("Win32_System_Services"));
}

#[test]
fn asks_for_no_extra_rights() {
    let m = include_str!("../assets/spillrom.manifest");
    assert!(m.contains(r#"level="asInvoker""#) && m.contains(r#"uiAccess="false""#));
}

#[test]
fn version_is_the_same_everywhere() {
    let v = env!("CARGO_PKG_VERSION");
    let rc = include_str!("../assets/spillrom.rc");
    assert!(rc.contains(&format!("\"{v}\"")), "assets/spillrom.rc: run tools/resource.ps1 after changing the version");
    assert!(rc.contains(&v.replace('.', ",")));
    assert!(include_str!("../CHANGELOG.md").contains(&format!("## {v}")));
    // The compiled resource holds the version as UTF-16.
    let res = include_bytes!("../assets/spillrom.res");
    let want: Vec<u8> = v.encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert!(res.windows(want.len()).any(|w| w == want), "assets/spillrom.res is older than the version");
}
