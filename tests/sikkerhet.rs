//! Appen skal bare lese. Disse testene stopper bygget hvis noen legger inn noe annet.
use std::fs;
use std::path::Path;

fn sources(d: &Path, out: &mut Vec<(String, String)>) {
    for e in fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push((p.display().to_string(), fs::read_to_string(&p).unwrap()));
        }
    }
}

#[test]
fn source_has_no_way_to_change_the_system() {
    let banned = [
        "TerminateProcess", "NtTerminate", "PROCESS_TERMINATE", "PROCESS_ALL_ACCESS", "PROCESS_SET_", "NtSetSystemInformation",
        "EmptyWorkingSet", "SetProcessWorkingSet", "SetPriorityClass", "DeleteFile", "remove_file", "remove_dir", "RemoveDirectory",
        "MoveFile", "fs::rename", "SHFileOperation", "ShellExecute", "Command::new", "process::Command", "CreateProcess", "RegSet",
        "RegCreate", "RegDelete", "ControlService", "ChangeServiceConfig", "OpenSCManager", "AdjustTokenPrivileges", "PowerSet",
        "TcpStream", "UdpSocket", "InternetOpen", "WinHttp", "PostMessage", "SendMessage", "GENERIC_WRITE", "FILE_FLAG_DELETE_ON_CLOSE",
    ];
    let mut all = vec![];
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
    assert!(all.len() > 8);
    for (p, s) in &all {
        for b in banned {
            assert!(!s.contains(b), "{p} inneholder {b}");
        }
    }
}

#[test]
fn no_network_dependencies() {
    // Cargo.lock dekker alle plattformer, så her spørres det om det som faktisk bygges for Windows.
    let out = std::process::Command::new(env!("CARGO"))
        .args(["tree", "--offline", "--locked", "--target", "x86_64-pc-windows-gnullvm", "-e", "normal", "--prefix", "none"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    let tree = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && tree.contains("eframe "));
    for b in ["reqwest", "hyper", "ureq", "curl", "tokio", "mio", "socket2", "rustls", "native-tls", "openssl", "sentry"] {
        assert!(!tree.lines().any(|l| l.starts_with(&format!("{b} "))), "nettverkspakke: {b}");
    }
}
