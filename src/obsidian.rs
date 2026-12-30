//! Opens the semester folder, and files in it, in Obsidian.
//!
//! Obsidian only follows links into vaults listed in its `obsidian.json`. It reads that file when it
//! starts and overwrites it while running, so a vault can only be added while Obsidian is closed.

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

type Result<T> = std::result::Result<T, String>;

pub const CHOOSE_VAULT: &str = "obsidian://choose-vault";

pub fn config_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("obsidian").join("obsidian.json"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Vault {
    pub id: String,
    /// Spelled as Obsidian has it. It compares paths letter by letter, so links must match.
    pub path: String,
}

fn normal(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

pub fn find_vault(config: &Path, dir: &Path) -> Option<Vault> {
    let value: Value = serde_json::from_str(&fs::read_to_string(config).ok()?).ok()?;
    let dir = normal(&dir.to_string_lossy());
    value.get("vaults")?.as_object()?.iter().find_map(|(id, v)| {
        let path = v.get("path")?.as_str()?;
        (normal(path) == dir).then(|| Vault { id: id.clone(), path: path.trim_end_matches(['\\', '/']).to_owned() })
    })
}

/// Adds a folder to Obsidian's vault list and leaves everything else in the file as it was.
/// Fails without changing anything if the file is not in the expected form.
pub fn register(config: &Path, dir: &Path) -> Result<Vault> {
    if let Some(v) = find_vault(config, dir) {
        return Ok(v);
    }
    let unexpected = || "Obsidian's vault list is not in the expected format".to_owned();
    let mut root: Map<String, Value> = match fs::read_to_string(config) {
        Ok(text) => {
            let map = serde_json::from_str(&text).map_err(|_| unexpected())?;
            fs::write(config.with_file_name("obsidian.json.semmanager-backup"), &text)
                .map_err(|e| format!("Could not back up Obsidian's vault list: {e}"))?;
            map
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(e) => return Err(format!("Could not read Obsidian's vault list: {e}")),
    };
    let vaults = root.entry("vaults").or_insert_with(|| json!({})).as_object_mut().ok_or_else(unexpected)?;
    if vaults.values().any(|v| v.get("path").and_then(Value::as_str).is_none()) {
        return Err(unexpected());
    }
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(millis);
    let id = format!("{:016x}", hasher.finish());
    let path = dir.to_string_lossy().trim_end_matches(['\\', '/']).replace('/', "\\");
    vaults.insert(id.clone(), json!({ "path": path, "ts": millis }));

    if let Some(parent) = config.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    crate::store::replace(config, &Value::Object(root).to_string())
        .map_err(|e| format!("Could not save Obsidian's vault list: {e}"))?;
    Ok(Vault { id, path })
}

pub fn vault_link(v: &Vault) -> String {
    format!("obsidian://open?vault={}", encode(&v.id))
}

/// `path` picks the vault whose folder contains the file, so vaults with equal names can't be mixed up.
pub fn file_link(v: &Vault, name: &str) -> String {
    format!("obsidian://open?path={}", encode(&format!("{}\\{name}", v.path)))
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn opens(name: &str) -> bool {
    matches!(crate::query::extension(name).as_str(), "md" | "pdf")
}

pub fn is_running() -> bool {
    let Ok(mut s) = sysinfo::System::new() else { return false };
    s.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    s.processes().values().any(|p| p.name().eq_ignore_ascii_case("obsidian.exe"))
}

/// The top-level folder Obsidian saves pasted images to.
pub fn attachments(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(".obsidian/app.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let path = value.get("attachmentFolderPath")?.as_str()?;
    let first = path.trim_start_matches("./").trim_start_matches('/').split('/').next()?;
    (!first.is_empty() && first != ".").then(|| first.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    const REAL: &str = r#"{"vaults":{"a63da854d710dd38":{"path":"G:\\My Drive\\NUS\\Y3S1","ts":1795955665786},"6567631f721a0c40":{"path":"C:\\x","ts":1,"open":true}},"cli":true}"#;

    fn config(t: &TempDir, text: &str) -> PathBuf {
        let c = t.path().join("obsidian.json");
        fs::write(&c, text).unwrap();
        c
    }

    #[test]
    fn registering_keeps_everything_else() {
        let t = TempDir::new();
        let c = config(&t, REAL);
        let v = register(&c, Path::new("G:/My Drive/NUS/Y3S2")).unwrap();
        assert_eq!(v.path, r"G:\My Drive\NUS\Y3S2");
        assert!(v.id.len() == 16 && v.id.chars().all(|c| c.is_ascii_hexdigit()));
        let after: Value = serde_json::from_str(&fs::read_to_string(&c).unwrap()).unwrap();
        let before: Value = serde_json::from_str(REAL).unwrap();
        assert_eq!(after["cli"], before["cli"]);
        for id in ["a63da854d710dd38", "6567631f721a0c40"] {
            assert_eq!(after["vaults"][id], before["vaults"][id]);
        }
        assert_eq!(after["vaults"].as_object().unwrap().len(), 3);
        assert_eq!(fs::read_to_string(t.path().join("obsidian.json.semmanager-backup")).unwrap(), REAL);
        assert_eq!(register(&c, Path::new(r"g:\my drive\nus\y3s2")).unwrap(), v, "only once");
    }

    #[test]
    fn an_unexpected_file_is_left_alone() {
        for text in ["not json", "[]", r#"{"vaults":[]}"#, r#"{"vaults":{"a":{"folder":"x"}}}"#] {
            let t = TempDir::new();
            let c = config(&t, text);
            assert!(register(&c, Path::new("C:\\y")).is_err(), "{text}");
            assert_eq!(fs::read_to_string(&c).unwrap(), text);
        }
    }

    #[test]
    fn links_escape_spaces_and_symbols() {
        let v = Vault { id: "ab".into(), path: r"G:\My Drive\NUS\Y3S2".into() };
        assert_eq!(
            file_link(&v, "C++ & 100% #1 é.pdf"),
            "obsidian://open?path=G%3A%5CMy%20Drive%5CNUS%5CY3S2%5CC%2B%2B%20%26%20100%25%20%231%20%C3%A9.pdf"
        );
        assert_eq!(vault_link(&v), "obsidian://open?vault=ab");
        assert!(opens("a.MD") && opens("b.pdf") && !opens("c.pptx"));
    }

    #[test]
    fn reads_the_attachment_folder() {
        let t = TempDir::new();
        fs::create_dir(t.path().join(".obsidian")).unwrap();
        for (set, want) in [("_images", Some("_images")), ("./_images/x", Some("_images")), ("/", None), ("", None)] {
            fs::write(t.path().join(".obsidian/app.json"), json!({ "attachmentFolderPath": set }).to_string()).unwrap();
            assert_eq!(attachments(t.path()).as_deref(), want, "{set}");
        }
    }
}
