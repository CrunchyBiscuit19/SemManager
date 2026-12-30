//! Settings that differ per computer. Tags are never stored here.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ops::Transfer;
use crate::store::META_FILE;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The folder that holds the semester folders.
    pub nus_dir: PathBuf,
    pub repos_dir: PathBuf,
    /// Command that opens a repo.
    pub editor: String,
    pub transfer: Transfer,
    pub last_semester: Option<PathBuf>,
    pub show_hidden: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let desktop = dirs::desktop_dir().unwrap_or_else(|| PathBuf::from("."));
        Settings {
            nus_dir: PathBuf::from(r"G:\My Drive\NUS"),
            repos_dir: desktop.join("NUSRepos"),
            editor: "code".into(),
            transfer: Transfer::Move,
            last_semester: None,
            show_hidden: false,
        }
    }
}

/// `SEMMANAGER_HOME` replaces the usual place, for trying the app without touching real settings.
fn home() -> PathBuf {
    if cfg!(test) {
        // Tests run side by side, so each thread gets its own.
        let thread = format!("target/test-home/{:?}", std::thread::current().id());
        return Path::new(env!("CARGO_MANIFEST_DIR")).join(thread.replace(['(', ')'], ""));
    }
    std::env::var_os("SEMMANAGER_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("SemManager"))
}

pub fn backups() -> PathBuf {
    home().join("backups")
}

impl Settings {
    pub fn load() -> Self {
        fs::read_to_string(home().join("settings.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        fs::create_dir_all(home())?;
        crate::store::replace(&home().join("settings.json"), &serde_json::to_string_pretty(self)?)
    }

    /// Semester folders that already have a meta file.
    pub fn semesters(&self) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = fs::read_dir(&self.nus_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join(META_FILE).is_file())
            .collect();
        found.extend(self.last_semester.clone().filter(|p| !found.contains(p) && p.join(META_FILE).is_file()));
        found.sort();
        found
    }
}

pub fn folder_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}
