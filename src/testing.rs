//! A folder that disappears after the test.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> Self {
        Self::inside(&std::env::temp_dir())
    }

    pub fn inside(parent: &Path) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("semmanager-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let path = parent.join(name);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        clear_readonly(&self.0);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Git marks its object files read-only, which stops Windows deleting them.
fn clear_readonly(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            clear_readonly(&e.path());
        } else if let Ok(m) = e.metadata() {
            let mut p = m.permissions();
            #[expect(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            let _ = std::fs::set_permissions(e.path(), p);
        }
    }
}

/// Run by hand on the drive the semester folders are on:
/// `SEMMANAGER_REAL_BIN=1 SEMMANAGER_TEST_DIR="G:\My Drive" cargo test real_drive -- --ignored --nocapture`
#[test]
#[ignore = "needs SEMMANAGER_TEST_DIR"]
fn real_drive() {
    use crate::model::{Item, Kind, tags};
    use crate::ops::{self, Transfer};
    use crate::{repos, scan, store::Store};
    use std::{fs, thread::sleep, time::Duration, time::Instant};

    let t = TempDir::inside(Path::new(&std::env::var("SEMMANAGER_TEST_DIR").unwrap()));
    let local = TempDir::new();
    let dir = t.path();
    let s = Store::new(dir, &local.path().join("backups"));
    s.create("Test").unwrap();

    let start = Instant::now();
    for i in 0..20 {
        let mut item = Item::new(Kind::File);
        item.tags = tags(&[("role", "notes")]);
        s.update(|m| m.items.insert(format!("f{i}.pdf"), item)).unwrap();
    }
    assert_eq!(s.load().unwrap().items.len(), 20);
    println!("20 saves: {:?}", start.elapsed());

    let source = local.path().join("a.pdf");
    fs::write(&source, vec![7u8; 3_000_000]).unwrap();
    let start = Instant::now();
    ops::bring_in(&source, dir, "f0.pdf", Transfer::Copy).unwrap();
    println!("3 MB copy: {:?}", start.elapsed());
    ops::bring_in(&source, dir, "moved.pdf", Transfer::Move).unwrap();
    assert!(!source.exists());

    // A rename made outside the app.
    s.update(|m| scan::refresh_fingerprints(m, &scan::read_dir(dir).unwrap())).unwrap();
    sleep(Duration::from_secs(3));
    fs::remove_file(dir.join("moved.pdf")).unwrap();
    fs::rename(dir.join("f0.pdf"), dir.join("renamed.pdf")).unwrap();
    let start = Instant::now();
    let disk = scan::read_dir(dir).unwrap();
    println!("listing: {:?}", start.elapsed());
    assert_eq!(scan::renames(&s.load().unwrap(), &disk), [("f0.pdf".to_owned(), "renamed.pdf".to_owned())]);
    ops::rename(dir, "renamed.pdf", "Renamed.pdf").unwrap();
    assert!(scan::read_dir(dir).unwrap().iter().any(|e| e.name == "Renamed.pdf"), "capitals only");

    let folder = local.path().join("folder");
    fs::create_dir_all(folder.join("sub")).unwrap();
    fs::write(folder.join("sub/x.txt"), "x").unwrap();
    ops::bring_in(&folder, dir, "Folder", Transfer::Move).unwrap();
    assert!(!folder.exists() && dir.join("Folder/sub/x.txt").exists());

    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git").arg("-C").arg(dir).args(args).output().unwrap().status.success());
    };
    git(&["init", "Repo"]);
    fs::write(dir.join("Repo/a.c"), "x").unwrap();
    println!("repo on drive: {:?}", repos::status(&dir.join("Repo")));
    assert!(scan::read_dir(dir).unwrap().iter().any(|e| e.name == "Repo" && e.is_repo));

    for n in ["Renamed.pdf", "Folder"] {
        ops::recycle(&dir.join(n)).unwrap();
        assert!(!dir.join(n).exists());
    }
}
