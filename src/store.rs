//! Freeplay's own files, all under %LOCALAPPDATA%\Freeplay. Nothing outside that folder is written here.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::games::Weight;
use crate::i18n::Lang;
use crate::session::Session;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lang: Lang,
    /// The welcome page has been read.
    pub welcomed: bool,
    /// Measure known games without being asked.
    pub auto: bool,
    /// Apps the user never wants to be told to close.
    pub keep: BTreeSet<String>,
    /// Programs the user has marked as games.
    pub added: Vec<String>,
    pub game: Option<String>,
    /// Corrections to how demanding a game looks.
    pub weight: BTreeMap<String, Weight>,
    pub size: [f32; 2],
}

impl Default for Settings {
    fn default() -> Self {
        Self { lang: Lang::Auto, welcomed: false, auto: true, keep: BTreeSet::new(), added: vec![], game: None, weight: BTreeMap::new(), size: [1160.0, 800.0] }
    }
}

/// `None` keeps everything in memory, for the demo and for tests.
#[derive(Clone, Debug, Default)]
pub struct Files {
    pub dir: Option<PathBuf>,
}

impl Files {
    pub fn user() -> Self {
        Self { dir: std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Freeplay")) }
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        serde_json::from_slice(&fs::read(self.dir.as_ref()?.join(name)).ok()?).ok()
    }

    /// Through a temporary file, so a power cut never leaves half a file behind.
    fn write<T: Serialize>(&self, name: &str, v: &T) -> io::Result<()> {
        let Some(d) = &self.dir else { return Ok(()) };
        let p = d.join(name);
        fs::create_dir_all(p.parent().unwrap_or(d))?;
        let tmp = p.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(v)?)?;
        fs::rename(&tmp, &p)
    }

    /// One value that cannot be read costs that value, not all the others.
    pub fn settings(&self) -> Settings {
        let found: serde_json::Map<String, serde_json::Value> = self.read("settings.json").unwrap_or_default();
        let mut good = serde_json::Map::new();
        for (k, v) in found {
            let one = serde_json::Map::from_iter([(k.clone(), v.clone())]);
            if serde_json::from_value::<Settings>(one.into()).is_ok() {
                good.insert(k, v);
            }
        }
        serde_json::from_value(good.into()).unwrap_or_default()
    }
    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        self.write("settings.json", s)
    }

    /// Newest first. Files that cannot be read are skipped, not deleted.
    pub fn sessions(&self) -> Vec<Session> {
        let Some(d) = &self.dir else { return vec![] };
        let mut v: Vec<Session> = fs::read_dir(d.join("sessions"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| serde_json::from_slice(&fs::read(e.path()).ok()?).ok())
            .collect();
        v.sort_by_key(|s| std::cmp::Reverse(s.begun));
        v
    }
    pub fn save_session(&self, s: &Session) -> io::Result<()> {
        self.write(&format!("sessions/{}.json", s.begun), s)
    }
    pub fn forget_session(&self, begun: u64) -> io::Result<()> {
        match &self.dir {
            Some(d) => fs::remove_file(d.join(format!("sessions/{begun}.json"))),
            None => Ok(()),
        }
    }

    fn reference_name(root: &Path) -> String {
        let n: String = root.to_string_lossy().to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        format!("disk/{}.json", n.chars().take(120).collect::<String>())
    }
    pub fn reference(&self, root: &Path) -> Option<crate::scan::Reference> {
        self.read(&Self::reference_name(root))
    }
    pub fn save_reference(&self, root: &Path, r: &crate::scan::Reference) -> io::Result<()> {
        self.write(&Self::reference_name(root), r)
    }
}
