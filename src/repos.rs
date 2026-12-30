//! Git repos are kept as links. Clones live in one folder outside Google Drive.
//! This module never commits, pushes, or deletes a clone.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ops;

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    NotCloned,
    /// Everything is on the remote.
    Clean,
    /// Work that exists only on this computer.
    Local { uncommitted: usize, unpushed: usize },
    Broken(String),
}

impl Status {
    pub fn text(&self) -> String {
        match self {
            Status::NotCloned => "Not cloned".into(),
            Status::Clean => "Cloned".into(),
            Status::Local { uncommitted, unpushed } => {
                let part = |n: usize, what: &str| (n > 0).then(|| format!("{n} {what}"));
                let parts: Vec<_> =
                    [part(*uncommitted, "uncommitted"), part(*unpushed, "unpushed")].into_iter().flatten().collect();
                parts.join(", ")
            }
            Status::Broken(e) => format!("Problem: {e}"),
        }
    }
}

fn git(dir: Option<&Path>, args: &[&str]) -> Result<String> {
    let mut c = Command::new("git");
    if let Some(d) = dir {
        c.arg("-C").arg(d);
    }
    // Drive has no file owners, which git otherwise refuses. A repo's own fsmonitor could run a program.
    c.args(["-c", "safe.directory=*", "-c", "core.fsmonitor=false"]);
    // There is no console to answer a question in. The sign-in window still works.
    c.args(args).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").env("LC_ALL", "C");
    no_window(&mut c);
    let out = c.output().map_err(|e| format!("Git could not be started: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err
        .lines()
        .find(|l| l.starts_with("fatal:") || l.starts_with("error:") || l.starts_with("remote:"))
        .or(err.lines().last())
        .unwrap_or("Git failed without saying why");
    Err(line.trim_start_matches("fatal: ").to_owned())
}

/// Stops a console window from flashing up.
pub fn no_window(c: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000);
    #[cfg(not(windows))]
    let _ = c;
}

/// Tidies a pasted link and strips any sign-in details, since the link is saved on Drive.
pub fn clean_url(text: &str) -> Result<String> {
    let text = text.trim();
    let text = text.strip_prefix("git clone ").unwrap_or(text).trim().trim_matches(['"', '\'']);
    let bad = || Err("Paste a link such as https://github.com/owner/repo".to_owned());
    if text.is_empty() || text.starts_with('-') || text.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return bad();
    }
    // git@github.com:owner/repo.git
    if !text.contains("://") {
        let Some((host, path)) = text.split_once(':') else { return bad() };
        let ok = host.contains('@') && !host.contains(['/', '\\']) && !path.is_empty() && !path.starts_with(':');
        return if ok { Ok(text.to_owned()) } else { bad() };
    }
    let Some((scheme, rest)) = text.split_once("://") else { return bad() };
    let scheme = scheme.to_lowercase();
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (user, host) = authority.rsplit_once('@').map_or((None, authority), |(u, h)| (Some(u), h));
    if host.is_empty() || path.is_empty() {
        return bad();
    }
    let path = path.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    match scheme.as_str() {
        "https" | "http" => {
            let mut parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            // A page inside the repo, copied from the browser.
            if host.eq_ignore_ascii_case("github.com") {
                parts.truncate(2);
                if parts.len() < 2 {
                    return bad();
                }
            }
            if parts.is_empty() {
                return bad();
            }
            Ok(format!("{scheme}://{host}/{}", parts.join("/")))
        }
        "ssh" => {
            // The user name is part of an SSH address, a password is not.
            let user = user.and_then(|u| u.split(':').next()).filter(|u| !u.is_empty());
            Ok(match user {
                Some(u) => format!("ssh://{u}@{host}/{path}"),
                None => format!("ssh://{host}/{path}"),
            })
        }
        _ => bad(),
    }
}

pub fn repo_name(url: &str) -> String {
    let last = url.trim_end_matches(['/', '\\']).rsplit(['/', ':', '\\']).next().unwrap_or_default();
    let name = last.strip_suffix(".git").unwrap_or(last);
    let name: String = name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).collect();
    if name.is_empty() || name.starts_with('.') { format!("repo{name}") } else { name }
}

/// The same repo reached by HTTPS or SSH, with or without `.git`.
fn identity(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    let u = u.strip_suffix(".git").unwrap_or(u);
    let u = match u.split_once("://") {
        Some((_, rest)) => rest.to_owned(),
        // git@host:owner/repo, but not C:\repo
        None if u.contains('@') => u.replacen(':', "/", 1),
        None => u.to_owned(),
    };
    let u = match u.split_once('/') {
        Some((host, path)) => format!("{}/{path}", host.rsplit('@').next().unwrap_or(host)),
        None => u,
    };
    u.replace('\\', "/").to_lowercase()
}

/// Where a repo is linked to. Prefers `origin`.
pub fn remote(dir: &Path) -> Result<String> {
    if let Ok(u) = git(Some(dir), &["remote", "get-url", "origin"]) {
        return Ok(u);
    }
    let names = git(Some(dir), &["remote"])?;
    match names.lines().collect::<Vec<_>>()[..] {
        [one] => git(Some(dir), &["remote", "get-url", one]),
        [] => Err("This repo has no remote, so there is no link to save. Push it somewhere first".into()),
        _ => Err("This repo has several remotes and none is called origin".into()),
    }
}

/// The folder a link is cloned to, and whether it is already there.
/// Another repo with the same name moves it to `name-2`.
pub fn clone_dir(base: &Path, url: &str) -> (PathBuf, bool) {
    let name = repo_name(url);
    for n in 1.. {
        let dir = base.join(if n == 1 { name.clone() } else { format!("{name}-{n}") });
        if !dir.exists() {
            return (dir, false);
        }
        if dir.join(".git").exists() && remote(&dir).is_ok_and(|r| identity(&r) == identity(url)) {
            return (dir, true);
        }
    }
    unreachable!()
}

pub fn clone(base: &Path, url: &str) -> Result<PathBuf> {
    let (dir, there) = clone_dir(base, url);
    if !there {
        std::fs::create_dir_all(base).map_err(|e| format!("{}: {e}", base.display()))?;
        git(None, &["clone", "--", url, &dir.to_string_lossy()])?;
    }
    Ok(dir)
}

pub fn status(dir: &Path) -> Status {
    if !dir.join(".git").exists() {
        return Status::NotCloned;
    }
    let count = |args: &[&str]| git(Some(dir), args).map(|t| t.lines().count());
    let all = || -> Result<(usize, usize)> {
        let uncommitted = count(&["status", "--porcelain"])?;
        let unpushed = count(&["log", "--oneline", "--branches", "--not", "--remotes"])?;
        Ok((uncommitted, unpushed + count(&["stash", "list"])?))
    };
    match all() {
        Ok((0, 0)) => Status::Clean,
        Ok((uncommitted, unpushed)) => Status::Local { uncommitted, unpushed },
        Err(e) => Status::Broken(e),
    }
}

/// Moves a repo out of the semester folder and returns the link that replaces it.
/// The original goes to the Recycle Bin only once the other copy is known to hold everything
/// and `save_link` has stored the link.
pub fn replace_with_link(source: &Path, base: &Path, save_link: impl FnOnce(&str) -> Result<()>) -> Result<String> {
    if source.join(".git").is_file() {
        return Err("This is a linked worktree or submodule, not a full repo. Move it yourself".into());
    }
    let raw = remote(source)?;
    let url = clean_url(&raw)?;
    move_out(source, base, &url, save_link)?;
    Ok(url)
}

fn move_out(source: &Path, base: &Path, url: &str, save_link: impl FnOnce(&str) -> Result<()>) -> Result<()> {
    let (dir, there) = clone_dir(base, url);
    if there {
        if status(source) != Status::Clean {
            return Err(format!(
                "{} is already a clone of this repo, and the copy on Drive has work that was never pushed. \
                 Push or move that work first",
                dir.display()
            ));
        }
    } else {
        std::fs::create_dir_all(base).map_err(|e| format!("{}: {e}", base.display()))?;
        let check = || -> Result<()> {
            ops::copy_all(source, &dir).map_err(|e| format!("Could not copy the repo: {e}"))?;
            if !ops::same(source, &dir).map_err(|e| e.to_string())? {
                return Err("The copied repo does not match the original".into());
            }
            for args in [&["rev-parse", "HEAD"][..], &["status", "--porcelain"], &["for-each-ref"]] {
                // An empty repo has no HEAD, so failing on both sides also counts as equal.
                if git(Some(source), args).ok() != git(Some(&dir), args).ok() {
                    return Err("The copied repo does not match the original".into());
                }
            }
            Ok(())
        };
        if let Err(e) = check() {
            return Err(format!("{e}. The original is untouched, and a partial copy is in {}", dir.display()));
        }
    }
    save_link(url)?;
    ops::recycle(source)
}

/// Opens a folder in the chosen editor. `code` is really `code.cmd`, which must be found by hand.
pub fn open_in_editor(editor: &str, dir: &Path) -> Result<()> {
    let editor = editor.trim().trim_matches('"');
    let program = if Path::new(editor).is_absolute() {
        Some(PathBuf::from(editor)).filter(|p| p.is_file())
    } else {
        std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .flat_map(|d| ["exe", "cmd", "bat"].map(|x| d.join(editor).with_added_extension(x)))
                .find(|p| p.is_file())
        })
    };
    let program = program.ok_or_else(|| format!("The editor \"{editor}\" was not found. Change it in Settings"))?;
    let mut c = Command::new(program);
    c.arg(dir);
    no_window(&mut c);
    c.spawn().map(|_| ()).map_err(|e| format!("The editor could not be started: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::fs;

    fn run(dir: &Path, args: &[&str]) {
        let mut all = vec!["-c", "user.name=Test", "-c", "user.email=test@example.com"];
        all.extend(args);
        git(Some(dir), &all).unwrap();
    }

    /// A "remote" and a clone of it with one pushed commit.
    fn setup(t: &TempDir) -> (String, PathBuf) {
        let remote = t.path().join("remotes/thing.git");
        fs::create_dir_all(&remote).unwrap();
        run(&remote, &["init", "--bare", "-b", "main"]);
        let url = remote.to_string_lossy().into_owned();
        let work = clone(&t.path().join("first"), &url).unwrap();
        run(&work, &["checkout", "-b", "main"]);
        fs::write(work.join("a.c"), "int main;").unwrap();
        run(&work, &["add", "."]);
        run(&work, &["commit", "-m", "one"]);
        run(&work, &["push", "-u", "origin", "main"]);
        (url, work)
    }

    #[test]
    fn links_lose_their_sign_in_details() {
        let ok = |a: &str, b: &str| assert_eq!(clean_url(a).unwrap(), b);
        ok("https://github.com/a/b.git", "https://github.com/a/b.git");
        ok("https://me:ghp_secret@github.com/a/b.git", "https://github.com/a/b.git");
        ok("  git clone https://github.com/a/b  ", "https://github.com/a/b");
        ok("https://github.com/a/b/tree/main/src?x=1#L2", "https://github.com/a/b");
        ok("https://gitlab.com/group/sub/b.git", "https://gitlab.com/group/sub/b.git");
        ok("git@github.com:a/b.git", "git@github.com:a/b.git");
        ok("ssh://git:pw@host.com/a/b.git", "ssh://git@host.com/a/b.git");
        for bad in ["", "hello", "--upload-pack=calc", "ext::sh -c x", "ext::x", "file:///c/x", "https://github.com/a", "C:\\x"] {
            assert!(clean_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn https_and_ssh_are_the_same_repo() {
        assert_eq!(identity("https://github.com/A/b.git"), identity("git@github.com:a/b"));
        assert_ne!(identity("https://github.com/a/b"), identity("https://github.com/c/b"));
        assert_eq!(repo_name("git@github.com:a/b.git"), "b");
    }

    #[test]
    fn clones_and_reports_local_work() {
        let t = TempDir::new();
        let (url, work) = setup(&t);
        let base = t.path().join("clones");
        assert_eq!(status(&base.join("thing")), Status::NotCloned);
        let dir = clone(&base, &url).unwrap();
        assert_eq!(status(&dir), Status::Clean);
        assert_eq!(clone(&base, &url).unwrap(), dir, "reuses the clone");

        fs::write(work.join("new.c"), "x").unwrap();
        assert_eq!(status(&work), Status::Local { uncommitted: 1, unpushed: 0 });
        run(&work, &["add", "."]);
        run(&work, &["commit", "-m", "two"]);
        assert_eq!(status(&work), Status::Local { uncommitted: 0, unpushed: 1 });
    }

    #[test]
    fn another_repo_with_the_same_name_gets_its_own_folder() {
        let t = TempDir::new();
        let (url, _) = setup(&t);
        let base = t.path().join("clones");
        fs::create_dir_all(base.join("thing")).unwrap();
        fs::write(base.join("thing/mine.txt"), "x").unwrap();
        assert_eq!(clone(&base, &url).unwrap(), base.join("thing-2"));
        assert!(base.join("thing/mine.txt").exists());
    }

    #[test]
    fn a_failed_clone_says_why() {
        let t = TempDir::new();
        let e = clone(&t.path().join("clones"), &t.path().join("nowhere").to_string_lossy()).unwrap_err();
        assert!(e.contains("does not exist") || e.contains("not appear"), "{e}");
    }

    #[test]
    fn moving_a_repo_out_keeps_unpushed_work() {
        let t = TempDir::new();
        let (url, work) = setup(&t);
        fs::write(work.join("draft.c"), "not committed").unwrap();
        let base = t.path().join("clones");
        move_out(&work, &base, &url, |_| Ok(())).unwrap();
        assert!(!work.exists());
        assert_eq!(fs::read_to_string(base.join("thing/draft.c")).unwrap(), "not committed");
        assert_eq!(status(&base.join("thing")), Status::Local { uncommitted: 1, unpushed: 0 });
    }

    #[test]
    fn moving_out_stops_when_work_would_be_lost() {
        let t = TempDir::new();
        let (url, work) = setup(&t);
        let base = t.path().join("clones");
        clone(&base, &url).unwrap();
        fs::write(work.join("draft.c"), "not committed").unwrap();
        assert!(move_out(&work, &base, &url, |_| Ok(())).is_err());
        assert!(work.join("draft.c").exists());
    }

    #[test]
    fn the_original_stays_if_the_link_cannot_be_saved() {
        let t = TempDir::new();
        let (url, work) = setup(&t);
        assert!(move_out(&work, &t.path().join("clones"), &url, |_| Err("disk full".into())).is_err());
        assert!(work.join("a.c").exists());
    }

    #[test]
    fn a_repo_without_a_remote_is_left_alone() {
        let t = TempDir::new();
        let dir = t.path().join("local");
        fs::create_dir_all(&dir).unwrap();
        run(&dir, &["init"]);
        assert!(replace_with_link(&dir, &t.path().join("clones"), |_| Ok(())).unwrap_err().contains("no remote"));
        assert!(dir.exists());
    }

    #[test]
    fn the_editor_gets_paths_with_spaces() {
        let t = TempDir::new();
        let (bin, repo) = (t.path().join("My Editor"), t.path().join("my repo & more"));
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&repo).unwrap();
        let editor = bin.join("edit.cmd");
        fs::write(&editor, "@echo off\r\n>\"%~dp0got.txt\" echo \"%~1\"\r\n").unwrap();
        open_in_editor(&editor.to_string_lossy(), &repo).unwrap();
        let got = (0..100).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            fs::read_to_string(bin.join("got.txt")).ok().filter(|t| !t.is_empty())
        });
        assert_eq!(got.unwrap().trim().trim_matches('"'), repo.to_string_lossy());
        assert!(open_in_editor("no-such-editor", &repo).unwrap_err().contains("Settings"));
    }
}
