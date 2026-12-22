//! The only file that can change anything outside Freeplay's own folder.
//!
//! Two things, both after the user has confirmed: ask an app to close, and move a folder that can
//! be rebuilt to the Recycle Bin. The rest opens places in Windows. `tests/safety.rs` fails if such
//! calls appear in any other file.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_WANTNUKEWARNING, FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IShellItem,
    SHCreateItemFromParsingName,
};
use windows::core::HSTRING;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetVolumeNameForVolumeMountPointW};
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_CLOSE};

use crate::i18n::t;
use crate::model::Family;
use crate::scan::{Class, rebuildable};
use crate::sys::{from_wide, wide};

/// Places in Windows and in the stores that Freeplay may open.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    StartupApps,
    TempFiles,
    RecycleBin,
    Folder(String),
    /// Address from the store's own list of installed games.
    Game(String),
    /// Starts an app that Freeplay asked to close.
    Program(String),
}

#[derive(Clone)]
pub enum Hands {
    Real,
    /// Notes what would have happened. Used by the demo and the tests.
    Pretend(Arc<Mutex<Vec<String>>>, Arc<Mutex<HashSet<String>>>),
}

impl Hands {
    pub fn pretend() -> Self {
        Hands::Pretend(Default::default(), Default::default())
    }

    /// The same message as the X on the window. The app decides what to do with it.
    pub fn ask_to_close(&self, f: &Family) -> Result<usize, String> {
        if !f.closable() {
            return Err(t("Denne kan ikke lukkes herfra.", "This one cannot be closed from here.").into());
        }
        if let Hands::Pretend(log, closed) = self {
            log.lock().unwrap().push(format!("close {}", f.key));
            closed.lock().unwrap().insert(f.key.clone());
            return Ok(1);
        }
        let pids: HashSet<u32> = f.procs.iter().map(|p| p.pid).collect();
        let (mut sent, mut refused) = (0, false);
        for (h, _) in crate::sys::windows::visible().into_iter().filter(|w| pids.contains(&w.1)) {
            unsafe {
                if PostMessageW(h, WM_CLOSE, 0, 0) != 0 {
                    sent += 1;
                } else {
                    refused |= GetLastError() == 5;
                }
            }
        }
        match sent {
            0 if refused => Err(t("Appen kjører som administrator, og Windows slipper ikke beskjeden gjennom. Lukk den selv.", "The app runs as administrator, and Windows blocks the message. Close it yourself.").into()),
            0 => Err(t("Appen har ikke noe vindu å lukke. Se etter ikonet ved klokken.", "The app has no window to close. Look for its icon by the clock.").into()),
            n => Ok(n),
        }
    }

    /// Blocks while Windows works. Call from a thread of its own.
    pub fn recycle(&self, path: &str, bytes: u64) -> Result<(), String> {
        let room = if matches!(self, Hands::Real) { bin_room(path) } else { Some(u64::MAX) };
        check_recycle(path, bytes, room)?;
        if let Hands::Pretend(log, _) = self {
            log.lock().unwrap().push(format!("recycle {path}"));
            return Ok(());
        }
        let fail = |e: windows::core::Error| tf_fail(&e.message());
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(fail)?;
            let r = (|| -> windows::core::Result<bool> {
                let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
                // Without "no confirmation": if Windows cannot recycle it, Windows itself asks before anything is lost.
                let flags = FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD | FOFX_EARLYFAILURE;
                op.SetOperationFlags(FILEOPERATION_FLAGS(flags.0 | FOF_WANTNUKEWARNING.0))?;
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
                op.DeleteItem(&item, None)?;
                op.PerformOperations()?;
                Ok(op.GetAnyOperationsAborted()?.as_bool())
            })();
            CoUninitialize();
            match r {
                Ok(false) if !Path::new(path).exists() => Ok(()),
                Ok(_) => Err(t("Mappen ble ikke flyttet. Er den i bruk?", "The folder was not moved. Is it in use?").into()),
                Err(e) => Err(fail(e)),
            }
        }
    }

    pub fn open(&self, p: &Place) -> Result<(), String> {
        let target = match p {
            Place::StartupApps => "ms-settings:startupapps".to_string(),
            Place::TempFiles => "ms-settings:storagesense".into(),
            Place::RecycleBin => "shell:RecycleBinFolder".into(),
            Place::Folder(d) if Path::new(d).is_dir() => d.clone(),
            Place::Game(u) if u.starts_with("steam://rungameid/") || u.starts_with("com.epicgames.launcher://apps/") => u.clone(),
            Place::Program(e) if e.to_lowercase().ends_with(".exe") && Path::new(e).is_file() => e.clone(),
            _ => return Err(t("Finner ikke stedet lenger.", "That place no longer exists.").into()),
        };
        if let Hands::Pretend(log, closed) = self {
            log.lock().unwrap().push(format!("open {target}"));
            if let Place::Program(e) = p {
                closed.lock().unwrap().remove(e.rsplit('\\').next().unwrap_or("").to_lowercase().as_str());
            }
            return Ok(());
        }
        // Programs expect to start in their own folder.
        let dir = match p {
            Place::Program(e) => wide(&Path::new(e).parent().unwrap_or(Path::new("")).to_string_lossy()),
            _ => vec![0],
        };
        let r = unsafe {
            ShellExecuteW(std::ptr::null_mut(), wide("open").as_ptr(), wide(&target).as_ptr(), std::ptr::null(), dir.as_ptr(), SW_SHOWNORMAL)
        };
        if r as usize > 32 { Ok(()) } else { Err(t("Windows klarte ikke å åpne det.", "Windows could not open it.").into()) }
    }
}

fn tf_fail(e: &str) -> String {
    crate::tf!("Windows sa nei: {e}", "Windows said no: {e}")
}

/// Everything that must hold before a folder is moved. Looked up again at the last moment, because
/// the disk may have changed since the scan. `room` is what the Recycle Bin takes, if Windows tells.
pub fn check_recycle(path: &str, bytes: u64, room: Option<u64>) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    let p = Path::new(path);
    let no = |a, b| Err(String::from(t(a, b)));
    let Ok(m) = std::fs::symlink_metadata(p) else {
        return no("Mappen finnes ikke lenger.", "The folder no longer exists.");
    };
    let low = path.to_lowercase();
    if !p.is_absolute() || !m.is_dir() || p.components().count() < 4 || low.contains("\\windows\\") || low.contains("..") {
        return no("Denne mappen kan ikke flyttes herfra.", "This folder cannot be moved from here.");
    }
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return no("Mappen er en kobling til et annet sted.", "The folder is a link to somewhere else.");
    }
    if rebuildable(p).is_none_or(|k| k.class() != Class::Rebuild) {
        return no("Freeplay kjenner ikke lenger igjen mappen som noe som kan gjenskapes.", "Freeplay no longer recognises the folder as something that can be rebuilt.");
    }
    match room {
        Some(room) if room >= bytes => Ok(()),
        Some(_) => no(
            "Mappen er større enn papirkurven, så Windows ville slettet den for godt. Slett den selv hvis du er sikker.",
            "The folder is larger than the Recycle Bin, so Windows would delete it for good. Delete it yourself if you are sure.",
        ),
        // Drives without a Recycle Bin end up here. There, deleting is for good.
        None => no(
            "Windows oppgir ikke hvor mye papirkurven tar på denne disken, så mappen kan bli slettet for godt. Slett den selv hvis du er sikker.",
            "Windows does not say how much the Recycle Bin takes on this drive, so the folder could be deleted for good. Delete it yourself if you are sure.",
        ),
    }
}

/// How much the Recycle Bin on this drive takes. Zero when the user or a policy has turned it off.
fn bin_room(path: &str) -> Option<u64> {
    let root: String = path.chars().take(3).collect();
    let mut b = [0u16; 64];
    if unsafe { GetVolumeNameForVolumeMountPointW(wide(&root).as_ptr(), b.as_mut_ptr(), 64) } == 0 {
        return None;
    }
    let name = from_wide(&b);
    let id = &name[name.find('{')?..=name.find('}')?];
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{id}");
    let read = |root: HKEY, key: &str, v: &str| {
        let (mut d, mut n) = (0u32, 4u32);
        let r = unsafe {
            RegGetValueW(root, wide(key).as_ptr(), wide(v).as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut d).cast(), &mut n)
        };
        (r == 0).then_some(d)
    };
    let policy = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    let off = |root| read(root, policy, "NoRecycleFiles").is_some_and(|v| v != 0);
    if off(HKEY_CURRENT_USER) || off(HKEY_LOCAL_MACHINE) || read(HKEY_CURRENT_USER, &key, "NukeOnDelete").is_some_and(|v| v != 0) {
        return Some(0);
    }
    Some((read(HKEY_CURRENT_USER, &key, "MaxCapacity")? as u64) << 20)
}
