//! Reads and writes `.semmanager.json`, the only place tags are kept.
//!
//! Every change rereads the file first and touches only what it must, because Google Drive may have
//! delivered another computer's edits since the last read.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::model::Item;

pub const META_FILE: &str = ".semmanager.json";
const VERSION: u32 = 1;

/// Background work also saves tags, and two rereads at once would lose one of the changes.
static SAVING: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub version: u32,
    pub semester: String,
    #[serde(default)]
    pub items: BTreeMap<String, Item>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StoreError {
    /// There is no meta file.
    Absent,
    /// It exists but cannot be read as one.
    Damaged(String),
    /// Written by a later version of the app.
    Newer(u32),
    Io(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            StoreError::Absent => write!(f, "This folder's {META_FILE} is gone"),
            StoreError::Damaged(e) => write!(f, "{META_FILE} is damaged: {e}"),
            StoreError::Newer(v) => {
                write!(f, "{META_FILE} was written by a newer SemManager (format {v}). Update this one first")
            }
            StoreError::Io(e) => write!(f, "{META_FILE} could not be read or saved: {e}"),
        }
    }
}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        StoreError::Io(e.to_string())
    }
}

type Result<T> = std::result::Result<T, StoreError>;

#[derive(Clone, Debug)]
pub struct Store {
    pub dir: PathBuf,
    /// The last good version, on this computer only.
    backup: PathBuf,
}

impl Store {
    pub fn new(dir: &Path, backups: &Path) -> Self {
        let name: String = dir
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        Store { dir: dir.to_owned(), backup: backups.join(format!("{name}.json")) }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(META_FILE)
    }

    pub fn exists(&self) -> bool {
        self.path().exists()
    }

    pub fn load(&self) -> Result<Meta> {
        let text = match fs::read_to_string(self.path()) {
            Ok(t) => t,
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(StoreError::Absent),
            Err(e) if e.kind() == ErrorKind::InvalidData => return Err(StoreError::Damaged(e.to_string())),
            Err(e) => return Err(e.into()),
        };
        let meta = parse(&text)?;
        // The backup is a convenience, so failing to write it must not stop anything.
        if fs::read_to_string(&self.backup).ok().as_deref() != Some(&text) {
            let _ = self.backup.parent().map(fs::create_dir_all);
            let _ = replace(&self.backup, &text);
        }
        Ok(meta)
    }

    /// Starts managing a folder. Never replaces an existing meta file.
    pub fn create(&self, semester: &str) -> Result<Meta> {
        if self.exists() {
            return self.load();
        }
        let meta = Meta {
            version: VERSION,
            semester: semester.to_owned(),
            items: BTreeMap::new(),
            extra: Map::new(),
        };
        self.save(&meta)?;
        Ok(meta)
    }

    /// Applies one change to the version on disk right now. Refuses if that version is absent or damaged.
    pub fn update<T>(&self, change: impl FnOnce(&mut Meta) -> T) -> Result<(Meta, T)> {
        let _one_at_a_time = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        let mut meta = self.load()?;
        let before = meta.clone();
        let out = change(&mut meta);
        if meta != before {
            self.save(&meta)?;
        }
        Ok((meta, out))
    }

    fn save(&self, meta: &Meta) -> Result<()> {
        let text = serde_json::to_string_pretty(meta).map_err(|e| StoreError::Io(e.to_string()))? + "\n";
        replace(&self.path(), &text)?;
        let _ = self.backup.parent().map(fs::create_dir_all);
        let _ = replace(&self.backup, &text);
        Ok(())
    }

    pub fn backup(&self) -> Option<Meta> {
        parse(&fs::read_to_string(&self.backup).ok()?).ok()
    }

    /// Puts the backup back. A damaged file is kept beside it under another name.
    pub fn restore(&self) -> Result<Meta> {
        let meta = self.backup().ok_or_else(|| StoreError::Io("there is no backup on this computer".into()))?;
        if self.exists() {
            let stamp = crate::clock::now().replace(':', "-");
            fs::rename(self.path(), self.dir.join(format!(".semmanager-damaged-{stamp}.json")))?;
        }
        self.save(&meta)?;
        Ok(meta)
    }

    /// Copies Google Drive leaves behind when two computers saved at once, such as `.semmanager (1).json`.
    pub fn conflicts(&self) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(&self.dir) else { return Vec::new() };
        entries
            .flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                n.starts_with(".semmanager")
                    && n.ends_with(".json")
                    && n != META_FILE
                    && !n.starts_with(".semmanager-damaged")
            })
            .map(|e| e.path())
            .collect()
    }

    /// Folds conflicting copies in. Items on one side are kept, and the newest edit wins the rest.
    pub fn merge_conflicts(&self) -> Result<Meta> {
        let copies = self.conflicts();
        let mut others = Vec::new();
        for c in &copies {
            others.push(parse(&fs::read_to_string(c)?)?);
        }
        let (meta, ()) = self.update(|m| others.into_iter().for_each(|o| merge(m, o)))?;
        for c in copies {
            trash::delete(&c).map_err(|e| StoreError::Io(e.to_string()))?;
        }
        Ok(meta)
    }
}

fn merge(into: &mut Meta, other: Meta) {
    for (name, theirs) in other.items {
        match into.items.get_mut(&name) {
            Some(ours) if ours.edited >= theirs.edited => {}
            Some(ours) => *ours = theirs,
            None => {
                into.items.insert(name, theirs);
            }
        }
    }
}

fn parse(text: &str) -> Result<Meta> {
    let damaged = |e: serde_json::Error| StoreError::Damaged(e.to_string());
    let value: Value = serde_json::from_str(text).map_err(damaged)?;
    match value.get("version").and_then(Value::as_u64) {
        Some(v) if v > u64::from(VERSION) => return Err(StoreError::Newer(v as u32)),
        _ => {}
    }
    serde_json::from_value(value).map_err(damaged)
}

/// Writes beside the target, then swaps it in, so a crash never leaves half a file.
pub fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".tmp");
    let temp = path.with_file_name(name);
    let mut file = fs::File::create(&temp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    // Drive or an antivirus may hold the target for a moment.
    let mut tries = 0;
    loop {
        match fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(_) if tries < 5 => {
                tries += 1;
                sleep(Duration::from_millis(60 * tries));
            }
            Err(e) => {
                let _ = fs::remove_file(&temp);
                return Err(e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, tags};
    use crate::testing::TempDir;

    fn store(t: &TempDir) -> Store {
        fs::create_dir_all(t.path().join("sem")).unwrap();
        Store::new(&t.path().join("sem"), &t.path().join("backups"))
    }

    fn item(role: &str, edited: &str) -> Item {
        let mut i = Item::new(Kind::File);
        i.tags = tags(&[("role", role)]);
        i.edited = Some(edited.into());
        i
    }

    #[test]
    fn two_writers_keep_both_changes() {
        let t = TempDir::new();
        let (a, b) = (store(&t), store(&t));
        a.create("Y3S2").unwrap();
        let _stale = b.load().unwrap();
        a.update(|m| m.items.insert("a.pdf".into(), item("notes", "1"))).unwrap();
        b.update(|m| m.items.insert("b.pdf".into(), item("question", "1"))).unwrap();
        assert_eq!(a.load().unwrap().items.len(), 2);
        assert!(!t.path().join("sem/.semmanager.json.tmp").exists());
    }

    #[test]
    fn a_damaged_file_is_never_overwritten() {
        let t = TempDir::new();
        let s = store(&t);
        s.create("Y3S2").unwrap();
        s.update(|m| m.items.insert("a.pdf".into(), item("notes", "1"))).unwrap();
        fs::write(s.path(), "{ half a fi").unwrap();
        assert!(matches!(s.update(|m| m.items.clear()), Err(StoreError::Damaged(_))));
        assert_eq!(fs::read_to_string(s.path()).unwrap(), "{ half a fi");
        assert_eq!(s.restore().unwrap().items.len(), 1);
        assert_eq!(s.load().unwrap().items.len(), 1);
        let kept = fs::read_dir(&s.dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("damaged"));
        assert!(kept);
        assert!(s.conflicts().is_empty());
    }

    #[test]
    fn an_absent_file_is_not_treated_as_empty() {
        let t = TempDir::new();
        let s = store(&t);
        s.create("Y3S2").unwrap();
        s.update(|m| m.items.insert("a.pdf".into(), item("notes", "1"))).unwrap();
        fs::remove_file(s.path()).unwrap();
        assert_eq!(s.update(|_| ()).unwrap_err(), StoreError::Absent);
        assert_eq!(s.restore().unwrap().items.len(), 1);
    }

    #[test]
    fn unknown_fields_and_categories_survive() {
        let t = TempDir::new();
        let s = store(&t);
        let text = r#"{"version":1,"semester":"Y3S2","colour":"red","items":{"a.pdf":{"kind":"file","rating":5,"tags":{"mood":["fine"]}}}}"#;
        fs::write(s.path(), text).unwrap();
        s.update(|m| m.semester = "changed".into()).unwrap();
        let after = fs::read_to_string(s.path()).unwrap();
        for kept in ["\"colour\"", "\"rating\"", "\"mood\""] {
            assert!(after.contains(kept), "{kept} lost");
        }
    }

    #[test]
    fn a_newer_format_is_left_alone() {
        let t = TempDir::new();
        let s = store(&t);
        fs::write(s.path(), r#"{"version":9,"semester":"Y3S2","items":[]}"#).unwrap();
        assert_eq!(s.update(|_| ()).unwrap_err(), StoreError::Newer(9));
    }

    #[test]
    fn the_newest_edit_wins_a_merge() {
        let mut ours = Meta { version: 1, semester: "Y".into(), items: BTreeMap::new(), extra: Map::new() };
        let mut theirs = ours.clone();
        ours.items.insert("same".into(), item("notes", "2027-01-01T00:00:00Z"));
        ours.items.insert("ours".into(), item("notes", "2027-01-01T00:00:00Z"));
        theirs.items.insert("same".into(), item("work", "2027-01-02T00:00:00Z"));
        theirs.items.insert("theirs".into(), item("notes", "2027-01-01T00:00:00Z"));
        merge(&mut ours, theirs);
        assert_eq!(ours.items.len(), 3);
        assert!(ours.items["same"].tags["role"].contains("work"));
    }

    #[test]
    fn finds_drive_conflict_copies() {
        let t = TempDir::new();
        let s = store(&t);
        s.create("Y3S2").unwrap();
        fs::write(s.dir.join(".semmanager (1).json"), "{}").unwrap();
        assert_eq!(s.conflicts().len(), 1);
    }
}
