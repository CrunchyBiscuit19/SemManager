//! Drives the real window code without a screen: finds controls by their text, clicks them, and
//! checks the files on disk. Set `SEMMANAGER_SHOTS` to a folder to save pictures.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Key, Modifiers, Vec2};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::testing::TempDir;

thread_local! {
    pub static LAUNCHED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct Bench {
    temp: TempDir,
    dir: PathBuf,
    ui: Harness<'static, App>,
}

const FILES: [(&str, &str); 6] = [
    ("CS3230_Lecture01Introduction.pdf", "lecture"),
    ("CS3230_Tutorial03.pdf", "tutorial 3"),
    ("CS3230_Tutorial03Solutions.pdf", "tutorial 3 answers"),
    ("CS3210_Final2425S1.pdf", "paper"),
    ("Y3S2_Calendar.ics", "calendar"),
    ("random.txt", "?"),
];

impl Bench {
    fn new() -> Self {
        let temp = TempDir::new();
        let dir = temp.path().join("NUS").join("Y3S2");
        fs::create_dir_all(dir.join(".obsidian")).unwrap();
        fs::create_dir_all(dir.join("_images")).unwrap();
        fs::write(dir.join(".obsidian/app.json"), r#"{"attachmentFolderPath":"_images"}"#).unwrap();
        for (name, text) in FILES {
            fs::write(dir.join(name), text).unwrap();
        }
        fs::create_dir(dir.join("Datasets")).unwrap();
        let settings = Settings {
            nus_dir: temp.path().join("NUS"),
            repos_dir: temp.path().join("NUSRepos"),
            transfer: Transfer::Copy,
            ..Settings::default()
        };
        let config = temp.path().join("obsidian.json");
        fs::write(&config, r#"{"vaults":{"0123456789abcdef":{"path":"C:\\other","ts":1}}}"#).unwrap();

        let ctx = egui::Context::default();
        let mut app = App::with(&ctx, settings, Some(config));
        app.obsidian_running = || false;
        let mut ui = Harness::builder()
            .with_size(Vec2::new(1360.0, 820.0))
            .with_max_steps(30)
            .with_step_dt(1.0 / 60.0)
            .wgpu_setup(graphics_card())
            .with_context_setup(|ctx| {
                // What eframe does for the real window.
                ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
                crate::ui::style(ctx);
            })
            .build_ui_state(
                |ui, app: &mut App| {
                    app.ctx = ui.ctx().clone();
                    app.tick();
                    crate::ui::draw(app, ui);
                },
                app,
            );
        ui.state_mut().choose_semester(&dir);
        let mut b = Bench { temp, dir, ui };
        b.settle();
        b
    }

    fn open() -> Self {
        let mut b = Bench::new();
        b.click("Manage");
        b
    }

    /// Draws until background work is finished.
    fn settle(&mut self) {
        for _ in 0..400 {
            // Long enough that separate clicks don't count as a double-click.
            self.ui.run_steps(12);
            if !self.ui.state().scanning && self.ui.state().busy.is_empty() {
                self.ui.run_steps(12);
                if !self.ui.state().scanning {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("background work never finished: {:?}", self.ui.state().busy);
    }

    fn repo_status(&mut self) -> Status {
        for _ in 0..500 {
            if let Some(s) = self.ui.state().repo_status.values().next() {
                return s.clone();
            }
            std::thread::sleep(Duration::from_millis(10));
            self.ui.run_steps(1);
        }
        panic!("the repo was never checked");
    }

    fn click(&mut self, label: &str) {
        self.ui.get_by_label(label).click();
        self.settle();
    }

    /// For text that also appears somewhere other than on a button.
    fn click_button(&mut self, label: &str) {
        let found: Vec<_> = self.ui.get_all_by_role_and_label(Role::Button, label).collect();
        found.last().unwrap().click();
        self.settle();
    }

    fn click_with(&mut self, label: &str, m: Modifiers) {
        self.ui.get_by_label(label).click_modifiers(m);
        self.settle();
    }

    fn press(&mut self, key: Key) {
        self.ui.key_press(key);
        self.settle();
    }

    fn query(&mut self, text: &str) {
        self.ui.state_mut().query_text = text.to_owned();
        self.ui.state_mut().query_typed();
        self.settle();
    }

    fn drop_files(&mut self, paths: &[PathBuf]) {
        for p in paths {
            self.ui.input_mut().dropped_files.push(Arc::new(Dropped(p.clone())));
        }
        self.settle();
    }

    fn visible(&self) -> Vec<String> {
        self.ui.state().visible().iter().map(|r| r.name.clone()).collect()
    }

    /// Tags as saved on disk, not as shown.
    fn saved(&self, name: &str) -> Vec<String> {
        let meta = Store::new(&self.dir, &self.temp.path().join("backups")).load().unwrap();
        meta.items
            .get(name)
            .map(|i| i.tags.iter().flat_map(|(k, v)| v.iter().map(move |x| format!("{k}:{x}"))).collect())
            .unwrap_or_default()
    }

    fn shot(&mut self, name: &str) {
        if let Some(dir) = std::env::var_os("SEMMANAGER_SHOTS") {
            self.ui.render().unwrap().save(Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
    }
}

/// The harness prefers Windows' software renderer, which crashes on Windows 10.
fn graphics_card() -> egui_wgpu::WgpuSetup {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.native_adapter_selector = Some(Arc::new(|adapters, _| {
        adapters
            .iter()
            .find(|a| a.get_info().device_type != egui_wgpu::wgpu::DeviceType::Cpu)
            .cloned()
            .ok_or_else(|| "no graphics card".to_owned())
    }));
    egui_wgpu::WgpuSetup::CreateNew(setup)
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn nothing_is_written_before_agreeing() {
    let mut b = Bench::new();
    b.shot("01-manage");
    assert!(!b.dir.join(crate::store::META_FILE).exists());
    b.click("Manage");
    assert!(b.dir.join(crate::store::META_FILE).exists());
    assert_eq!(b.visible().len(), 7, "images and dot-folders are hidden: {:?}", b.visible());
    b.shot("02-open");
}

#[test]
fn tagging_one_and_several() {
    let mut b = Bench::open();
    b.click("CS3230_Tutorial03Solutions.pdf");
    b.shot("03-suggest");
    b.click("Use these");
    assert_eq!(
        b.saved("CS3230_Tutorial03Solutions.pdf"),
        ["activity:tutorial", "module:CS3230", "number:03", "role:solution", "scope:module"]
    );
    b.click_with("CS3230_Tutorial03.pdf", Modifiers::COMMAND);
    b.shot("04-several");
    // The filter list also has checkboxes with counts, so this text belongs to the editor alone.
    b.click_button("cheatsheet");
    assert!(b.saved("CS3230_Tutorial03.pdf").contains(&"role:cheatsheet".to_owned()));
    assert!(b.saved("CS3230_Tutorial03Solutions.pdf").contains(&"role:cheatsheet".to_owned()));
    b.click_button("cheatsheet");
    assert!(!b.saved("CS3230_Tutorial03Solutions.pdf").contains(&"role:cheatsheet".to_owned()));
    assert!(b.saved("CS3230_Tutorial03Solutions.pdf").contains(&"role:solution".to_owned()));
}

#[test]
fn typing_a_topic() {
    let mut b = Bench::open();
    b.click("random.txt");
    let hint = "CS3230";
    let field = b.ui.get_all_by_role(Role::TextInput).find(|n| {
        n.accesskit_node().placeholder().is_some_and(|p| p == hint)
    });
    let field = field.expect("module field");
    field.focus();
    field.type_text("cs3230");
    b.settle();
    b.press(Key::Enter);
    assert_eq!(b.saved("random.txt"), ["module:CS3230"]);
}

#[test]
fn filtering_with_boxes_switch_and_text() {
    let mut b = Bench::open();
    b.ui.key_press_modifiers(Modifiers::COMMAND, Key::A);
    b.settle();
    b.click("Use these");
    b.click("tutorial  2");
    assert_eq!(b.ui.state().query_text, "activity:tutorial");
    b.click("solution  1");
    assert_eq!(b.ui.state().query_text, "activity:tutorial and role:solution");
    assert_eq!(b.visible(), ["CS3230_Tutorial03Solutions.pdf"]);
    b.shot("05-filter");
    b.click("OR");
    assert_eq!(b.ui.state().query_text, "activity:tutorial or role:solution");
    assert_eq!(b.visible().len(), 2);
    b.click("solution  1");
    assert_eq!(b.ui.state().query_text, "activity:tutorial");

    b.query("module:CS3230 and (role:question or role:solution)");
    assert_eq!(b.visible().len(), 2);
    assert_eq!(b.ui.state().selected.len(), 1, "files the filter hides are no longer selected");
    b.shot("06-mixed");
    b.query("module:CS3230 and (");
    assert_eq!(b.visible().len(), 2, "keeps the last working filter");
    b.shot("07-mistake");
    b.click("Clear");
    assert_eq!(b.visible().len(), 7);
}

#[test]
fn adding_files_by_dropping() {
    let mut b = Bench::open();
    let downloads = b.temp.path().join("Downloads");
    fs::create_dir_all(&downloads).unwrap();
    fs::write(downloads.join("cs3230 tutorial 4.pdf"), "new").unwrap();
    fs::write(downloads.join("data.csv"), "1,2").unwrap();
    b.drop_files(&[downloads.join("cs3230 tutorial 4.pdf"), downloads.join("data.csv")]);
    b.shot("08-add");
    let Some(Dialog::AddFiles { files, .. }) = &mut b.ui.state_mut().dialog else { panic!("no dialog") };
    assert_eq!(files[0].name(), "CS3230_Tutorial04.pdf");
    files[1].keep_name = true;
    b.settle();
    b.click_button("Add");
    assert_eq!(fs::read_to_string(b.dir.join("CS3230_Tutorial04.pdf")).unwrap(), "new");
    assert!(b.dir.join("data.csv").exists() && downloads.join("data.csv").exists());
    assert!(b.saved("CS3230_Tutorial04.pdf").contains(&"activity:tutorial".to_owned()));
    assert!(b.ui.state().dialog.is_none());
    assert_eq!(b.ui.state().selected.len(), 2);
    b.shot("09-added");

    // The same name again must be refused, not overwritten.
    b.drop_files(&[downloads.join("cs3230 tutorial 4.pdf")]);
    b.ui.get_by_label("CS3230_Tutorial04.pdf already exists");
    b.click_button("Add");
    assert!(b.ui.state().dialog.is_some());
    b.shot("10-taken");
}

#[test]
fn moving_removes_the_original() {
    let mut b = Bench::open();
    let file = b.temp.path().join("cs3230 lab 2.pdf");
    fs::write(&file, "x").unwrap();
    b.drop_files(std::slice::from_ref(&file));
    b.click("Move");
    b.click_button("Add");
    assert!(b.dir.join("CS3230_Lab02.pdf").exists() && !file.exists());
    assert_eq!(b.ui.state().settings.transfer, Transfer::Move);
}

#[test]
fn renaming_keeps_tags_and_warns_about_links() {
    let mut b = Bench::open();
    fs::write(b.dir.join("CS3230_Notes.md"), "see [[CS3230_Tutorial03.pdf]]").unwrap();
    b.click("CS3230_Tutorial03.pdf");
    b.click("Use these");
    b.press(Key::F2);
    b.ui.get_by_label_contains("These notes link to it");
    b.shot("11-rename");
    let Some(Dialog::Rename { text, .. }) = &mut b.ui.state_mut().dialog else { panic!("no dialog") };
    *text = "CS3230_Tutorial03Graphs.pdf".into();
    b.settle();
    b.click("Rename");
    assert!(b.dir.join("CS3230_Tutorial03Graphs.pdf").exists() && !b.dir.join("CS3230_Tutorial03.pdf").exists());
    assert!(b.saved("CS3230_Tutorial03Graphs.pdf").contains(&"role:question".to_owned()));
    assert!(b.saved("CS3230_Tutorial03.pdf").is_empty());
}

#[test]
fn renames_made_elsewhere_keep_tags() {
    let mut b = Bench::open();
    b.click("CS3210_Final2425S1.pdf");
    b.click("Use these");
    fs::rename(b.dir.join("CS3210_Final2425S1.pdf"), b.dir.join("past.pdf")).unwrap();
    b.ui.state_mut().rescan();
    b.settle();
    assert!(b.saved("past.pdf").contains(&"assessment:final".to_owned()));
    assert!(b.visible().contains(&"past.pdf".to_owned()));
}

#[test]
fn a_missing_file_can_be_found_again() {
    let mut b = Bench::open();
    b.click("CS3210_Final2425S1.pdf");
    b.click("Use these");
    fs::remove_file(b.dir.join("CS3210_Final2425S1.pdf")).unwrap();
    fs::write(b.dir.join("edited copy.pdf"), "a different size").unwrap();
    b.ui.state_mut().rescan();
    b.settle();
    assert!(!b.saved("CS3210_Final2425S1.pdf").is_empty(), "tags are kept");
    b.shot("12-missing");
    b.click("Find the file…");
    b.shot("13-relink");
    b.click_button("edited copy.pdf");
    assert!(b.saved("edited copy.pdf").contains(&"assessment:final".to_owned()));
}

#[test]
fn removing_goes_through_the_recycle_bin_dialog() {
    let mut b = Bench::open();
    b.click("random.txt");
    b.press(Key::Delete);
    assert!(b.dir.join("random.txt").exists());
    b.shot("14-remove");
    b.click("Remove");
    assert!(!b.dir.join("random.txt").exists());
}

#[test]
fn obsidian_gets_the_vault_once_and_files_open_in_it() {
    let mut b = Bench::open();
    b.click("Open in Obsidian");
    let config = fs::read_to_string(b.temp.path().join("obsidian.json")).unwrap();
    assert!(config.contains("Y3S2") && config.contains("0123456789abcdef"));
    LAUNCHED.with_borrow(|l| assert!(l.last().unwrap().starts_with("obsidian://open?vault=")));

    for _ in 0..2 {
        b.ui.get_by_label("CS3230_Tutorial03.pdf").click();
        b.ui.run_steps(2);
    }
    LAUNCHED.with_borrow(|l| {
        let last = l.last().unwrap();
        assert!(last.starts_with("obsidian://open?path=") && last.ends_with("Y3S2%5CCS3230_Tutorial03.pdf"), "{last}");
    });
    assert_eq!(fs::read_to_string(b.temp.path().join("obsidian.json")).unwrap(), config);
}

#[test]
fn obsidian_must_be_closed_first() {
    let mut b = Bench::open();
    b.ui.state_mut().obsidian_running = || true;
    b.click("Open in Obsidian");
    b.shot("15-close-obsidian");
    let config = || fs::read_to_string(b.temp.path().join("obsidian.json")).unwrap();
    assert!(!config().contains("Y3S2"));
    b.ui.state_mut().obsidian_running = || false;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        b.ui.run_steps(1);
    }
    assert!(b.ui.state().dialog.is_none());
    assert!(fs::read_to_string(b.temp.path().join("obsidian.json")).unwrap().contains("Y3S2"));
}

#[test]
fn repo_links() {
    let mut b = Bench::open();
    b.ui.state_mut().show(Dialog::AddRepo {
        url: "https://me:secret@github.com/org/assignment-1.git".into(),
        name: String::new(),
        module: "cs3230".into(),
        note: None,
        error: None,
    });
    b.settle();
    b.shot("16-repo");
    b.click("Add");
    let text = fs::read_to_string(b.dir.join(crate::store::META_FILE)).unwrap();
    assert!(text.contains("https://github.com/org/assignment-1.git") && !text.contains("secret"));
    assert_eq!(b.saved("assignment-1"), ["module:CS3230", "scope:module"]);
    assert_eq!(b.repo_status(), Status::NotCloned);
    b.shot("17-repo-added");
}

#[test]
fn a_damaged_meta_file_offers_the_backup() {
    let mut b = Bench::open();
    b.click("random.txt");
    b.click("notes");
    fs::write(b.dir.join(crate::store::META_FILE), "{ broken").unwrap();
    b.ui.state_mut().rescan();
    b.settle();
    b.shot("18-damaged");
    b.click("Restore from backup");
    assert_eq!(b.saved("random.txt"), ["role:notes"]);
    assert!(b.ui.state().semester.as_ref().unwrap().error.is_none());
}

#[test]
fn a_repo_folder_can_become_a_link() {
    let mut b = Bench::open();
    let git = |dir: &Path, args: &[&str]| {
        let who = ["-c", "user.name=Test", "-c", "user.email=test@example.com"];
        let out = std::process::Command::new("git").arg("-C").arg(dir).args(who).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    let repo = b.dir.join("assignment-1");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]);
    git(&repo, &["remote", "add", "origin", "https://github.com/org/assignment-1.git"]);
    fs::write(repo.join("a.c"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-m", "never pushed"]);
    b.ui.state_mut().rescan();
    b.settle();
    b.click("assignment-1");
    b.click_button("work");
    b.shot("19-repo-folder");
    b.click("Replace with link…");
    b.click("Replace");
    assert!(!repo.exists());
    assert_eq!(b.saved("assignment-1"), ["role:work"], "tags are kept");
    assert_eq!(b.repo_status(), Status::Local { uncommitted: 0, unpushed: 1 });
    assert_eq!(fs::read_to_string(b.temp.path().join("NUSRepos/assignment-1/a.c")).unwrap(), "x");
    b.shot("20-repo-link");
}

#[test]
fn a_file_stays_open_after_it_stops_matching() {
    let mut b = Bench::open();
    b.query("role:none");
    b.click("random.txt");
    b.click_button("notes");
    assert!(!b.visible().contains(&"random.txt".to_owned()));
    b.click_button("semester");
    assert_eq!(b.saved("random.txt"), ["role:notes", "scope:semester"]);
}

#[test]
fn light_mode() {
    let mut b = Bench::open();
    b.ui.ctx.set_theme(egui::Theme::Light);
    b.ui.key_press_modifiers(Modifiers::COMMAND, Key::A);
    b.settle();
    b.click("Use these");
    b.query("module:CS3230 or missing");
    b.shot("21-light");
}

#[test]
fn a_dropped_repo_only_leaves_its_link() {
    let mut b = Bench::open();
    let repo = b.temp.path().join("lab-2");
    fs::create_dir_all(&repo).unwrap();
    for args in [&["init"][..], &["remote", "add", "origin", "git@github.com:org/lab-2.git"]] {
        assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap().status.success());
    }
    b.drop_files(std::slice::from_ref(&repo));
    b.click_button("Add");
    assert!(repo.exists() && !b.dir.join("lab-2").exists());
    let link = Store::new(&b.dir, &b.temp.path().join("backups")).load().unwrap().items["lab-2"].url.clone();
    assert_eq!(link.as_deref(), Some("git@github.com:org/lab-2.git"));
}

#[test]
fn creating_a_repo() {
    let mut b = Bench::open();
    // Stands in for the clone, so nothing goes over the network.
    let clone = b.temp.path().join("NUSRepos/lab-1");
    fs::create_dir_all(&clone).unwrap();
    for args in [&["init"][..], &["remote", "add", "origin", "https://github.com/me/lab-1.git"]] {
        assert!(std::process::Command::new("git").arg("-C").arg(&clone).args(args).output().unwrap().status.success());
    }
    b.ui.state_mut().settings.editor = "no-such-editor".into();
    b.ui.state_mut().create_repo = |_, _| Err("You already have a GitHub repo called lab-1".into());
    b.click("Add  ▼");
    b.click("New git repo…");
    let Some(Dialog::NewRepo { name, module, private, .. }) = &mut b.ui.state_mut().dialog else { panic!("no dialog") };
    assert!(*private, "private unless chosen otherwise");
    (*name, *module) = ("random.txt".into(), "cs3230".into());
    b.settle();
    b.click("Create");
    b.ui.get_by_label("There is already something called random.txt");

    let Some(Dialog::NewRepo { name, .. }) = &mut b.ui.state_mut().dialog else { panic!("no dialog") };
    *name = "lab-1".into();
    b.settle();
    b.click("Create");
    b.ui.get_by_label("You already have a GitHub repo called lab-1");
    b.shot("22-new-repo");
    assert!(b.saved("lab-1").is_empty());

    b.ui.state_mut().create_repo = |name, private| {
        assert!(private);
        Ok(format!("https://github.com/me/{name}.git"))
    };
    b.click("Create");
    assert!(b.ui.state().dialog.is_none());
    assert_eq!(b.saved("lab-1"), ["module:CS3230", "scope:module"]);
    // It got as far as the editor, which this test does not have.
    assert!(b.ui.state().message.as_ref().unwrap().0.contains("no-such-editor"));
    assert_eq!(b.repo_status(), Status::Clean, "an empty repo has nothing to push");
}
