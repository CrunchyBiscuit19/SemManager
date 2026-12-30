//! Compares the folder on disk with the meta file.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::clock;
use crate::model::{Item, Kind, Tags, missing_required};
use crate::query::Subject;
use crate::store::Meta;

#[derive(Clone, Debug, PartialEq)]
pub struct DiskEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    /// Unix seconds.
    pub modified: i64,
    /// A folder that is itself a git repo.
    pub is_repo: bool,
}

pub fn read_dir(dir: &Path) -> std::io::Result<Vec<DiskEntry>> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        // A file can vanish between listing and reading it.
        let Ok(m) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        out.push(DiskEntry {
            is_dir: m.is_dir(),
            size: if m.is_dir() { 0 } else { m.len() },
            modified: m.modified().map(clock::unix).unwrap_or(0),
            is_repo: m.is_dir() && e.path().join(".git").exists(),
            name,
        });
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    Ok(out)
}

/// Hidden from the list: dot-files, Office lock files, and Obsidian's pasted images.
pub fn is_hidden(name: &str, attachments: Option<&str>) -> bool {
    name.starts_with('.')
        || name.starts_with("~$")
        || name.eq_ignore_ascii_case("desktop.ini")
        || attachments.is_some_and(|a| a.eq_ignore_ascii_case(name))
}

/// Notes the current size and time of every tagged file, so a later rename can be recognized.
pub fn refresh_fingerprints(meta: &mut Meta, disk: &[DiskEntry]) {
    for e in disk {
        if let Some(item) = meta.items.get_mut(&e.name) {
            item.size = (!e.is_dir).then_some(e.size);
            item.modified = Some(clock::from_unix(e.modified));
        }
    }
}

/// Finds files renamed outside the app: (old name, new name).
/// Only unambiguous pairs count, since a wrong match would move tags to the wrong file.
pub fn renames(meta: &Meta, disk: &[DiskEntry]) -> Vec<(String, String)> {
    let on_disk = |name: &str| disk.iter().any(|e| e.name == name);
    let gone: Vec<(&String, &Item)> = meta
        .items
        .iter()
        .filter(|(n, i)| i.kind != Kind::Repo && !on_disk(n))
        .collect();
    let new: Vec<&DiskEntry> =
        disk.iter().filter(|e| !meta.items.contains_key(&e.name) && !is_hidden(&e.name, None)).collect();
    let same = |i: &Item, e: &DiskEntry| {
        let time = i.modified.as_deref().and_then(clock::to_unix);
        // Drive reports times to two seconds, like FAT.
        (i.kind == Kind::Folder) == e.is_dir
            && time.is_some_and(|t| (t - e.modified).abs() <= 2)
            && (e.is_dir || (e.size > 0 && i.size == Some(e.size)))
    };
    gone.iter()
        .filter_map(|(old, item)| {
            let mut hits = new.iter().filter(|e| same(item, e));
            let hit = hits.next()?;
            let unique = hits.next().is_none() && gone.iter().filter(|(_, i)| same(i, hit)).count() == 1;
            unique.then(|| ((*old).clone(), hit.name.clone()))
        })
        .collect()
}

/// Moves an entry to a new name, unless the new name already has tags.
pub fn rename_entry(meta: &mut Meta, old: &str, new: &str) -> bool {
    if old == new || meta.items.contains_key(new) {
        return false;
    }
    match meta.items.remove(old) {
        Some(item) => {
            meta.items.insert(new.to_owned(), item);
            true
        }
        None => false,
    }
}

/// One line in the table.
#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub kind: Kind,
    pub tags: Tags,
    pub url: Option<String>,
    pub size: Option<u64>,
    pub modified: Option<i64>,
    /// Tagged, but not in the folder right now.
    pub missing: bool,
    /// A git repo sitting in the semester folder instead of a link.
    pub is_repo_folder: bool,
    pub states: Vec<&'static str>,
}

impl Row {
    pub fn subject(&self) -> Subject<'_> {
        Subject { name: &self.name, kind: self.kind, tags: &self.tags, states: &self.states }
    }
}

pub fn rows(meta: &Meta, disk: &[DiskEntry], attachments: Option<&str>, show_hidden: bool) -> Vec<Row> {
    let finish = |mut r: Row| {
        if r.tags.values().all(|v| v.is_empty()) {
            r.states.push("untagged");
        }
        if !missing_required(&r.tags).is_empty() {
            r.states.push("incomplete");
        }
        if r.missing {
            r.states.push("missing");
        }
        r
    };
    // A link and a folder may share a name, so the kind is part of the key.
    let mut out: BTreeMap<(String, bool), Row> = BTreeMap::new();
    for e in disk {
        let item = meta.items.get(&e.name);
        let item = item.filter(|i| i.kind != Kind::Repo);
        if !show_hidden && item.is_none() && is_hidden(&e.name, attachments) {
            continue;
        }
        out.insert(
            (e.name.clone(), false),
            finish(Row {
                name: e.name.clone(),
                kind: if e.is_dir { Kind::Folder } else { Kind::File },
                tags: item.map(|i| i.tags.clone()).unwrap_or_default(),
                url: None,
                size: (!e.is_dir).then_some(e.size),
                modified: Some(e.modified),
                missing: false,
                is_repo_folder: e.is_repo,
                states: Vec::new(),
            }),
        );
    }
    for (name, i) in &meta.items {
        // A missing file without tags has nothing left to keep.
        let untagged = i.tags.values().all(|v| v.is_empty());
        if i.kind != Kind::Repo && (untagged || out.contains_key(&(name.clone(), false))) {
            continue;
        }
        let row = finish(Row {
            name: name.clone(),
            kind: i.kind,
            tags: i.tags.clone(),
            url: i.url.clone(),
            size: i.size,
            modified: i.modified.as_deref().and_then(clock::to_unix),
            missing: i.kind != Kind::Repo,
            is_repo_folder: false,
            states: Vec::new(),
        });
        out.insert((name.clone(), i.kind == Kind::Repo), row);
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tags;
    use serde_json::Map;

    fn disk(name: &str, size: u64, modified: i64) -> DiskEntry {
        DiskEntry { name: name.into(), is_dir: false, size, modified, is_repo: false }
    }

    fn meta(entries: &[(&str, u64, i64)]) -> Meta {
        let mut m = Meta { version: 1, semester: "Y3S2".into(), items: BTreeMap::new(), extra: Map::new() };
        for (n, s, t) in entries {
            let mut i = Item::new(Kind::File);
            i.tags = tags(&[("role", "notes")]);
            i.size = Some(*s);
            i.modified = Some(clock::from_unix(*t));
            m.items.insert((*n).into(), i);
        }
        m
    }

    #[test]
    fn a_rename_elsewhere_keeps_its_tags() {
        let mut m = meta(&[("old.pdf", 10, 1000), ("other.pdf", 20, 1000)]);
        let d = [disk("new.pdf", 10, 1001), disk("other.pdf", 20, 1000)];
        assert_eq!(renames(&m, &d), [("old.pdf".to_owned(), "new.pdf".to_owned())]);
        assert!(rename_entry(&mut m, "old.pdf", "new.pdf"));
        assert!(!m.items["new.pdf"].tags.is_empty());
    }

    #[test]
    fn unclear_renames_are_left_for_the_user() {
        let m = meta(&[("old.pdf", 10, 1000)]);
        assert!(renames(&m, &[disk("a.pdf", 10, 1000), disk("b.pdf", 10, 1000)]).is_empty());
        assert!(renames(&m, &[disk("a.pdf", 11, 1000)]).is_empty());
        assert!(renames(&m, &[disk("a.pdf", 10, 5000)]).is_empty());
        let two = meta(&[("x.pdf", 10, 1000), ("y.pdf", 10, 1000)]);
        assert!(renames(&two, &[disk("a.pdf", 10, 1000)]).is_empty());
    }

    #[test]
    fn missing_files_stay_listed_with_their_tags() {
        let r = rows(&meta(&[("gone.pdf", 10, 1000)]), &[disk("new.pdf", 99, 5)], None, false);
        assert_eq!(r.len(), 2);
        let gone = r.iter().find(|r| r.name == "gone.pdf").unwrap();
        assert!(gone.missing && gone.states.contains(&"missing") && !gone.tags.is_empty());
        assert!(r.iter().find(|r| r.name == "new.pdf").unwrap().states.contains(&"untagged"));
    }

    #[test]
    fn hidden_things_stay_hidden() {
        let d = [disk(".semmanager.json", 1, 1), disk("_images", 1, 1), disk("~$a.docx", 1, 1), disk("a.md", 1, 1)];
        let names = |show| -> Vec<String> {
            rows(&meta(&[]), &d, Some("_images"), show).into_iter().map(|r| r.name).collect()
        };
        assert_eq!(names(false), ["a.md"]);
        assert_eq!(names(true).len(), 4);
    }

    #[test]
    fn a_repo_link_is_not_missing() {
        let mut m = meta(&[]);
        let mut i = Item::new(Kind::Repo);
        i.url = Some("https://github.com/a/b.git".into());
        m.items.insert("b".into(), i);
        assert!(!rows(&m, &[], None, false)[0].missing);
        // A folder with the same name must not hide the link, or the other way round.
        let mut folder = disk("b", 0, 1);
        folder.is_dir = true;
        let r = rows(&m, &[folder], None, false);
        assert_eq!(r.iter().map(|r| r.kind).collect::<Vec<_>>(), [Kind::Folder, Kind::Repo]);
    }
}
