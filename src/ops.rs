//! Changes to files on disk. Nothing here overwrites an existing file.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transfer {
    Move,
    Copy,
}

type Result<T> = std::result::Result<T, String>;

fn free(target: &Path) -> Result<()> {
    match target.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
        Ok(_) => Err(format!("{} already exists", target.file_name().unwrap_or_default().to_string_lossy())),
    }
}

/// Brings a file or folder into the semester folder under a new name.
/// The copy is built under a hidden name and compared with the original before it appears.
pub fn bring_in(source: &Path, dir: &Path, name: &str, how: Transfer) -> Result<()> {
    if let Some(p) = crate::naming::problem(name) {
        return Err(p);
    }
    let target = dir.join(name);
    free(&target)?;
    let source = source.canonicalize().map_err(|e| format!("{}: {e}", source.display()))?;
    let home = dir.canonicalize().map_err(|e| e.to_string())?;
    if home.starts_with(&source) {
        return Err("That folder contains the semester folder".into());
    }
    // On the same drive a move is only a rename.
    if how == Transfer::Move && fs::rename(&source, &target).is_ok() {
        return Ok(());
    }
    let temp = dir.join(format!(".semmanager-adding-{name}"));
    let copied = copy_all(&source, &temp).and_then(|()| same(&source, &temp)).and_then(|same| {
        if same { Ok(()) } else { Err(io::Error::other("the copy does not match the original")) }
    });
    if let Err(e) = copied {
        delete_own(&temp);
        return Err(format!("Could not copy {name}: {e}"));
    }
    if let Err(e) = free(&target).and_then(|()| fs::rename(&temp, &target).map_err(|e| e.to_string())) {
        delete_own(&temp);
        return Err(e);
    }
    if how == Transfer::Move {
        let gone = if source.is_dir() { fs::remove_dir_all(&source) } else { fs::remove_file(&source) };
        gone.map_err(|e| format!("{name} was added, but the original could not be removed: {e}"))?;
    }
    Ok(())
}

/// Removes a partial copy made by this module.
fn delete_own(path: &Path) {
    let _ = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
}

pub fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return fs::copy(from, to).map(|_| ());
    }
    fs::create_dir(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        copy_all(&e.path(), &to.join(e.file_name()))?;
    }
    Ok(())
}

/// Compares contents, not just sizes.
pub fn same(a: &Path, b: &Path) -> io::Result<bool> {
    if a.is_dir() {
        let list = |p: &Path| -> io::Result<Vec<_>> {
            let mut v = fs::read_dir(p)?.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()?;
            v.sort();
            Ok(v)
        };
        let names = list(a)?;
        if !b.is_dir() || names != list(b)? {
            return Ok(false);
        }
        for n in names {
            if !same(&a.join(&n), &b.join(&n))? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    if fs::metadata(a)?.len() != fs::metadata(b)?.len() {
        return Ok(false);
    }
    let (mut fa, mut fb) = (fs::File::open(a)?, fs::File::open(b)?);
    let (mut ba, mut bb) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        let n = fa.read(&mut ba)?;
        if n == 0 {
            return Ok(true);
        }
        fb.read_exact(&mut bb[..n])?;
        if ba[..n] != bb[..n] {
            return Ok(false);
        }
    }
}

pub fn rename(dir: &Path, old: &str, new: &str) -> Result<()> {
    if let Some(p) = crate::naming::problem(new) {
        return Err(p);
    }
    // Changing only the capitals names the same file, so it is not "taken".
    if old.to_lowercase() != new.to_lowercase() {
        free(&dir.join(new))?;
    }
    fs::rename(dir.join(old), dir.join(new)).map_err(|e| format!("Could not rename {old}: {e}"))
}

pub fn recycle(path: &Path) -> Result<()> {
    // Tests must not fill the real Recycle Bin.
    #[cfg(test)]
    if std::env::var_os("SEMMANAGER_REAL_BIN").is_none() {
        delete_own(path);
        return if path.exists() { Err("not deleted".into()) } else { Ok(()) };
    }
    trash::delete(path).map_err(|e| format!("Could not move {} to the Recycle Bin: {e}", path.display()))
}

/// Notes that link to a file: `[[name]]`, `![[name#page=2|300]]`. Notes may omit `.md`.
pub fn notes_linking_to(dir: &Path, name: &str) -> Vec<String> {
    let target = name.strip_suffix(".md").unwrap_or(name).to_lowercase();
    let links = |text: &str| {
        text.split("[[").skip(1).any(|rest| {
            let link = rest.split("]]").next().unwrap_or_default();
            let link = link.split(['|', '#', '\\']).next().unwrap_or_default().trim().to_lowercase();
            link.strip_suffix(".md").unwrap_or(&link) == target
        })
    };
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("md")))
        .filter(|e| fs::read_to_string(e.path()).is_ok_and(|t| links(&t)))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Git repos below the top of a folder.
pub fn repos_inside(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_name() == ".git" {
                out.push(dir.to_owned());
            } else if depth > 0 && e.file_type().is_ok_and(|t| t.is_dir()) {
                walk(&p, depth - 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, 4, &mut out);
    out.retain(|p| p != dir);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn setup() -> (TempDir, PathBuf, PathBuf) {
        let t = TempDir::new();
        let (from, sem) = (t.path().join("Downloads"), t.path().join("sem"));
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&sem).unwrap();
        fs::write(from.join("a.pdf"), "hello").unwrap();
        (t, from, sem)
    }

    #[test]
    fn move_and_copy() {
        let (_t, from, sem) = setup();
        bring_in(&from.join("a.pdf"), &sem, "CS1_A.pdf", Transfer::Copy).unwrap();
        assert!(from.join("a.pdf").exists());
        bring_in(&from.join("a.pdf"), &sem, "CS1_B.pdf", Transfer::Move).unwrap();
        assert!(!from.join("a.pdf").exists());
        assert_eq!(fs::read_to_string(sem.join("CS1_B.pdf")).unwrap(), "hello");
        assert_eq!(fs::read_dir(&sem).unwrap().count(), 2);
    }

    #[test]
    fn never_overwrites() {
        let (_t, from, sem) = setup();
        fs::write(sem.join("b.pdf"), "keep").unwrap();
        assert!(bring_in(&from.join("a.pdf"), &sem, "b.pdf", Transfer::Move).is_err());
        fs::write(sem.join("c.pdf"), "c").unwrap();
        assert!(rename(&sem, "c.pdf", "B.pdf").is_err());
        assert_eq!(fs::read_to_string(sem.join("b.pdf")).unwrap(), "keep");
        assert!(from.join("a.pdf").exists());
        rename(&sem, "b.pdf", "B.pdf").unwrap();
    }

    #[test]
    fn folders_and_their_contents() {
        let (_t, from, sem) = setup();
        fs::create_dir(from.join("sub")).unwrap();
        fs::write(from.join("sub/x"), "x").unwrap();
        bring_in(&from, &sem, "Data", Transfer::Copy).unwrap();
        assert!(same(&from, &sem.join("Data")).unwrap());
        fs::write(sem.join("Data/sub/x"), "y").unwrap();
        assert!(!same(&from, &sem.join("Data")).unwrap());
        assert!(bring_in(sem.parent().unwrap(), &sem, "Loop", Transfer::Copy).is_err());
    }

    #[test]
    fn finds_links_in_notes() {
        let (_t, _, sem) = setup();
        fs::write(sem.join("n1.md"), "see ![[CS1_Lab04.pdf#page=2|300]]").unwrap();
        fs::write(sem.join("n2.md"), "see [[cs1_lab04.pdf]] and [[Other]]").unwrap();
        fs::write(sem.join("n3.md"), "CS1_Lab04.pdf").unwrap();
        let mut hits = notes_linking_to(&sem, "CS1_Lab04.pdf");
        hits.sort();
        assert_eq!(hits, ["n1.md", "n2.md"]);
        assert_eq!(notes_linking_to(&sem, "Other.md"), ["n2.md"]);
    }

    #[test]
    fn finds_repos_deeper_down() {
        let (_t, _, sem) = setup();
        fs::create_dir_all(sem.join("project/code/.git")).unwrap();
        assert_eq!(repos_inside(&sem.join("project")), [sem.join("project/code")]);
        assert!(repos_inside(&sem.join("project/code")).is_empty());
    }
}
