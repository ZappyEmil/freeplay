//! Finds installed games from the files the stores keep on this machine. Nothing is looked up online.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::Registry::*;

use crate::fit::Need;
use crate::fmt::GB;
use crate::sys::{Volume, registry_keys, registry_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Steam,
    Epic,
    Gog,
    Xbox,
    Riot,
    Roblox,
    /// Added by the user.
    Own,
}

impl Store {
    pub fn name(self) -> &'static str {
        match self {
            Store::Steam => "Steam",
            Store::Epic => "Epic Games",
            Store::Gog => "GOG",
            Store::Xbox => "Xbox",
            Store::Riot => "Riot",
            Store::Roblox => "Roblox",
            Store::Own => crate::i18n::t("Lagt til av deg", "Added by you"),
        }
    }

    /// Programs a game from this store needs while it runs. Never suggest closing them.
    pub fn launchers(self) -> &'static [&'static str] {
        match self {
            Store::Steam => &["steam.exe", "steamwebhelper.exe", "steamservice.exe"],
            Store::Epic => &["epicgameslauncher.exe", "epicwebhelper.exe"],
            Store::Gog => &["galaxyclient.exe"],
            Store::Riot => &["riotclientservices.exe", "vgtray.exe"],
            Store::Xbox => &["xboxpcapp.exe", "gamingservices.exe"],
            Store::Roblox | Store::Own => &[],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Game {
    pub id: String,
    pub name: String,
    pub store: Store,
    pub dir: PathBuf,
    /// Program used for the icon.
    pub exe: Option<PathBuf>,
    pub bytes: u64,
    pub played: Option<u64>,
    /// Address that asks the store to start the game.
    pub launch: Option<String>,
}

impl Game {
    pub fn owns(&self, exe: &str) -> bool {
        let e = exe.to_lowercase();
        if self.store == Store::Own {
            return self.exe.as_ref().is_some_and(|x| x.to_string_lossy().to_lowercase() == e);
        }
        let d = self.dir.to_string_lossy().to_lowercase();
        e.strip_prefix(d.trim_end_matches('\\')).is_some_and(|r| r.starts_with('\\'))
    }

    /// How demanding the game looks, judged by its size on disk alone.
    pub fn weight(&self) -> Weight {
        match self.bytes as f64 / GB {
            0.0 => Weight::Medium,
            g if g < 5.0 => Weight::Light,
            g if g < 40.0 => Weight::Medium,
            _ => Weight::Heavy,
        }
    }
}

/// A starting point until the game has been measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    Light,
    Medium,
    Heavy,
}

impl Weight {
    /// Games adapt to the machine they run on, so an estimate never asks for most of it.
    pub fn need(self, ram: u64, vram: u64) -> Need {
        let (r, v) = match self {
            Weight::Light => (3.0, 2.0),
            Weight::Medium => (8.0, 5.0),
            Weight::Heavy => (12.0, 8.0),
        };
        let r = (r * GB).min(ram as f64 * 0.6);
        let v = if vram > 0 { (v * GB).min(vram as f64 * 0.75) } else { v * GB / 2.0 };
        Need { ram: r as u64, commit: (r * 1.3) as u64, vram: v as u64 }
    }
}

/// Steam's text format: `"key" "value"`, with nested blocks in braces. Gives flat (path, value) pairs.
pub fn vdf(text: &str) -> Vec<(String, String)> {
    let (mut out, mut stack, mut key) = (vec![], vec![], None::<String>);
    let mut it = text.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                let mut s = String::new();
                while let Some(c) = it.next() {
                    match c {
                        '\\' => s.extend(it.next()),
                        '"' => break,
                        c => s.push(c),
                    }
                }
                match key.take() {
                    Some(k) => out.push((format!("{}/{}", stack.join("/"), k).to_lowercase(), s)),
                    None => key = Some(s),
                }
            }
            '{' => stack.push(key.take().unwrap_or_default()),
            '}' => {
                stack.pop();
                key = None;
            }
            _ => {}
        }
    }
    out
}

fn steam_app(text: &str, library: &Path) -> Option<Game> {
    let v = vdf(text);
    let get = |k: &str| v.iter().find(|x| x.0 == format!("appstate/{k}")).map(|x| x.1.clone());
    let (id, name) = (get("appid")?, get("name")?);
    let bytes: u64 = get("sizeondisk")?.parse().ok()?;
    // Shared runtimes live in the same list as games.
    let tool = id == "228980" || ["Proton ", "Steam Linux Runtime", "SteamVR", "Steamworks "].iter().any(|t| name.starts_with(t));
    if tool || bytes == 0 {
        return None;
    }
    Some(Game {
        launch: Some(format!("steam://rungameid/{id}")),
        id: format!("steam:{id}"),
        name,
        store: Store::Steam,
        dir: library.join("steamapps").join("common").join(get("installdir")?),
        exe: None,
        bytes,
        played: get("lastplayed").and_then(|t| t.parse().ok()).filter(|t| *t > 0),
    })
}

fn steam(out: &mut Vec<Game>) {
    let Some(root) = registry_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") else { return };
    let root = PathBuf::from(root.replace('/', "\\"));
    let list = fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let mut dirs: Vec<PathBuf> = vdf(&list).into_iter().filter(|x| x.0.ends_with("/path")).map(|x| x.1.into()).collect();
    dirs.push(root);
    dirs.sort();
    dirs.dedup_by_key(|d| d.to_string_lossy().to_lowercase());
    for d in dirs {
        for e in fs::read_dir(d.join("steamapps")).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.starts_with("appmanifest_")
                && n.ends_with(".acf")
                && let Ok(t) = fs::read_to_string(e.path())
            {
                out.extend(steam_app(&t, &d));
            }
        }
    }
}

fn epic_app(text: &str) -> Option<Game> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let s = |k: &str| v[k].as_str().map(String::from);
    if !v["AppCategories"].as_array()?.iter().any(|c| c == "games") {
        return None;
    }
    let (dir, app) = (PathBuf::from(s("InstallLocation")?), s("AppName")?);
    Some(Game {
        id: format!("epic:{app}"),
        name: s("DisplayName")?,
        store: Store::Epic,
        exe: s("LaunchExecutable").filter(|e| !e.is_empty()).map(|e| dir.join(e.replace('/', "\\"))),
        dir,
        bytes: v["InstallSize"].as_u64().unwrap_or(0),
        played: None,
        launch: Some(format!("com.epicgames.launcher://apps/{}%3A{}%3A{app}?action=launch&silent=true", s("CatalogNamespace")?, s("CatalogItemId")?)),
    })
}

fn epic(out: &mut Vec<Game>) {
    let dir = env_dir("ProgramData").join(r"Epic\EpicGamesLauncher\Data\Manifests");
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().extension().is_some_and(|x| x == "item")
            && let Ok(t) = fs::read_to_string(e.path())
        {
            out.extend(epic_app(&t));
        }
    }
}

fn gog(out: &mut Vec<Game>) {
    let root = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    for id in registry_keys(HKEY_LOCAL_MACHINE, root) {
        let get = |k: &str| registry_text(HKEY_LOCAL_MACHINE, &format!("{root}\\{id}"), k);
        // Add-ons point to the game they belong to.
        if get("dependsOn").is_some_and(|d| !d.is_empty()) {
            continue;
        }
        if let (Some(name), Some(dir)) = (get("gameName"), get("path")) {
            out.push(Game {
                id: format!("gog:{id}"),
                name,
                store: Store::Gog,
                dir: dir.into(),
                exe: get("exe").map(PathBuf::from),
                bytes: 0,
                played: None,
                launch: None,
            });
        }
    }
}

fn xbox(out: &mut Vec<Game>, volumes: &[Volume]) {
    for v in volumes {
        for e in fs::read_dir(format!(r"{}:\XboxGames", v.letter)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if e.path().join(r"Content\MicrosoftGame.config").exists() {
                out.push(Game { id: format!("xbox:{name}"), name, store: Store::Xbox, dir: e.path(), exe: None, bytes: 0, played: None, launch: None });
            }
        }
    }
}

fn riot(out: &mut Vec<Game>) {
    let root = env_dir("ProgramData").join(r"Riot Games\Metadata");
    for e in fs::read_dir(root).into_iter().flatten().flatten() {
        let id = e.file_name().to_string_lossy().to_string();
        let name = match id.split('.').next() {
            Some("league_of_legends") if id.ends_with(".live") => "League of Legends",
            Some("valorant") if id.ends_with(".live") => "VALORANT",
            _ => continue,
        };
        let Ok(t) = fs::read_to_string(e.path().join(format!("{id}.product_settings.yaml"))) else { continue };
        let line = t.lines().find_map(|l| l.trim().strip_prefix("product_install_full_path:"));
        if let Some(dir) = line.map(|l| PathBuf::from(l.trim().trim_matches('"').replace('/', "\\")))
            && dir.exists()
        {
            out.push(Game { id: format!("riot:{id}"), name: name.into(), store: Store::Riot, dir, exe: None, bytes: 0, played: None, launch: None });
        }
    }
}

fn roblox(out: &mut Vec<Game>) {
    let dir = env_dir("LOCALAPPDATA").join(r"Roblox\Versions");
    let exe = fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path().join("RobloxPlayerBeta.exe")).find(|p| p.exists());
    if let Some(exe) = exe {
        out.push(Game { id: "roblox".into(), name: "Roblox".into(), store: Store::Roblox, dir, exe: Some(exe), bytes: 0, played: None, launch: None });
    }
}

fn env_dir(k: &str) -> PathBuf {
    std::env::var_os(k).map(PathBuf::from).unwrap_or_default()
}

pub fn own(exe: &str) -> Game {
    let p = PathBuf::from(exe);
    let file = p.file_name().map_or(String::new(), |f| f.to_string_lossy().to_string());
    Game {
        id: format!("own:{}", exe.to_lowercase()),
        name: crate::model::pretty(&file),
        store: Store::Own,
        dir: p.parent().map(PathBuf::from).unwrap_or_default(),
        exe: Some(p),
        bytes: 0,
        played: None,
        launch: None,
    }
}

/// The program that shares its name with the game, otherwise the largest one near the top of the
/// folder. Installers and crash reporters are skipped.
fn main_exe(dir: &Path, name: &str) -> Option<PathBuf> {
    let skip = ["unins", "setup", "crash", "redist", "report", "prereq", "installer", "dotnet", "easyanticheat", "vc_", "directx"];
    let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let name = plain(name);
    let mut best: Option<(u64, PathBuf)> = None;
    let mut queue = vec![(dir.to_path_buf(), 0)];
    let mut seen = 0;
    while let Some((d, depth)) = queue.pop() {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            seen += 1;
            if seen > 4000 {
                return best.map(|b| b.1);
            }
            let Ok(ty) = e.file_type() else { continue };
            let n = e.file_name().to_string_lossy().to_lowercase();
            if skip.iter().any(|s| n.contains(s)) {
                continue;
            }
            if ty.is_dir() && depth < 3 {
                queue.push((e.path(), depth + 1));
            } else if n.ends_with(".exe") {
                let stem = plain(n.trim_end_matches(".exe"));
                let same = stem.len() > 2 && (name.contains(&stem) || stem.contains(&name));
                let len = e.metadata().map_or(0, |m| m.len()) + if same { 1 << 40 } else { 0 };
                if best.as_ref().is_none_or(|b| len > b.0) {
                    best = Some((len, e.path()));
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// Most recently played first.
pub fn installed(volumes: &[Volume], added: &[String]) -> Vec<Game> {
    let mut v = vec![];
    steam(&mut v);
    epic(&mut v);
    gog(&mut v);
    xbox(&mut v, volumes);
    riot(&mut v);
    roblox(&mut v);
    v.extend(added.iter().map(|e| own(e)));
    for g in &mut v {
        if g.exe.is_none() {
            g.exe = main_exe(&g.dir, &g.name);
        }
    }
    v.sort_by(|a, b| b.played.cmp(&a.played).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACF: &str = "\"AppState\"\n{\n\t\"appid\"\t\t\"42\"\n\t\"name\"\t\t\"A \\\"Quoted\\\" Game\"\n\t\"installdir\"\t\t\"Folder\"\n\t\"LastPlayed\"\t\t\"1790000000\"\n\t\"SizeOnDisk\"\t\t\"50000000000\"\n\t\"InstalledDepots\"\n\t{\n\t\t\"1\"\n\t\t{\n\t\t\t\"size\"\t\t\"8\"\n\t\t}\n\t}\n}";

    #[test]
    fn reads_steam_manifests() {
        let g = steam_app(ACF, Path::new(r"D:\Lib")).unwrap();
        assert_eq!((g.name.as_str(), g.bytes, g.played), ("A \"Quoted\" Game", 50_000_000_000, Some(1_790_000_000)));
        assert_eq!(g.dir, Path::new(r"D:\Lib\steamapps\common\Folder"));
        assert!(g.owns(r"d:\lib\STEAMAPPS\common\folder\bin\game.exe"));
        assert!(!g.owns(r"D:\Lib\steamapps\common\Folder 2\game.exe"), "a longer folder name is another game");
        assert!(steam_app(&ACF.replace("\"42\"", "\"228980\""), Path::new("")).is_none());
        assert!(steam_app(&ACF.replace("50000000000", "0"), Path::new("")).is_none());
        assert!(steam_app("\"AppState\" { \"appid\"", Path::new("")).is_none(), "cut-off files are skipped");
    }

    #[test]
    fn reads_library_folders() {
        let v = vdf("\"libraryfolders\"\n{\n\"0\"\n{\n\"path\"\t\"C:\\\\Steam\"\n\"apps\"\n{\n\"730\" \"1\"\n}\n}\n\"1\"\n{\n\"path\" \"E:\\\\Spill\"\n}\n}");
        let p: Vec<_> = v.iter().filter(|x| x.0.ends_with("/path")).map(|x| x.1.as_str()).collect();
        assert_eq!(p, [r"C:\Steam", r"E:\Spill"]);
    }

    #[test]
    fn epic_engines_and_plugins_are_not_games() {
        let j = |c: &str| format!(r#"{{"DisplayName":"X","InstallLocation":"E:\\X","AppName":"x","CatalogNamespace":"n","CatalogItemId":"i","LaunchExecutable":"Bin/x.exe","InstallSize":7,"AppCategories":["public","{c}"]}}"#);
        let g = epic_app(&j("games")).unwrap();
        assert_eq!(g.exe.unwrap(), Path::new(r"E:\X\Bin\x.exe"));
        assert!(epic_app(&j("engines")).is_none());
        assert!(epic_app("not json").is_none());
    }
}
