//! The window's state and everything that changes it. Drawing is in `ui`.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::model::{self, Item, Kind, Tags};
use crate::obsidian::{self, Vault};
use crate::ops::{self, Transfer};
use crate::query::{self, Expr, Mode};
use crate::repos::{self, Status};
use crate::scan::{self, DiskEntry, Row};
use crate::settings::{self, Settings, folder_name};
use crate::store::{Meta, Store, StoreError};
use crate::{clock, naming};

/// A row's name, and whether it is a repo link. A link may share a folder's name.
pub type Id = (String, bool);

pub fn id(row: &Row) -> Id {
    (row.name.clone(), row.kind == Kind::Repo)
}

pub struct Semester {
    pub store: Store,
    pub meta: Meta,
    pub disk: Vec<DiskEntry>,
    pub rows: Vec<Row>,
    pub attachments: Option<String>,
    pub conflicts: usize,
    /// Set while tags cannot be read or saved.
    pub error: Option<StoreError>,
}

impl Semester {
    pub fn name(&self) -> String {
        folder_name(&self.store.dir)
    }
}

pub struct Scan {
    meta: Result<Meta, StoreError>,
    disk: Result<Vec<DiskEntry>, String>,
    attachments: Option<String>,
    conflicts: usize,
}

fn scan(store: &Store) -> Scan {
    Scan {
        meta: store.load(),
        disk: scan::read_dir(&store.dir).map_err(|e| format!("The semester folder could not be read: {e}")),
        attachments: obsidian::attachments(&store.dir),
        conflicts: store.conflicts().len(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenWith {
    Editor,
    Explorer,
}

pub struct NewFile {
    pub source: PathBuf,
    pub original: String,
    pub ext: String,
    pub prefix: String,
    pub title: String,
    pub keep_name: bool,
    pub error: Option<String>,
    pub warning: Option<String>,
}

impl NewFile {
    pub fn name(&self) -> String {
        if self.keep_name { self.original.clone() } else { naming::build(&self.prefix, &self.title, &self.ext) }
    }

    pub fn tags(&self) -> Tags {
        let name = self.name();
        let mut t = naming::suggest(&name);
        // A kept name says nothing about the module, so the chosen one is used.
        if naming::is_course_code(self.prefix.trim()) {
            model::add(&mut t, "scope", "module");
            model::add(&mut t, "module", &self.prefix);
        }
        t
    }
}

pub enum Dialog {
    AddFiles { files: Vec<NewFile>, transfer: Transfer, working: bool },
    AddRepo { url: String, name: String, module: String, note: Option<String>, error: Option<String> },
    NewRepo { name: String, module: String, private: bool, working: bool, error: Option<String> },
    Rename { id: Id, text: String, links: Option<Vec<String>>, error: Option<String> },
    Remove { ids: Vec<Id> },
    Relink { old: String },
    ReplaceRepo { name: String },
    Manage { dir: PathBuf, files: usize, folders: usize },
    /// Waiting for Obsidian to close so the vault can be added.
    Vault { file: Option<String>, checked: Instant, closed: bool },
    Settings(Settings),
}

enum Msg {
    Scanned { generation: u64, scan: Box<Scan> },
    Added { failed: Vec<(PathBuf, String)>, names: Vec<String> },
    Links { name: String, notes: Vec<String> },
    RepoStatus(HashMap<String, Status>),
    RepoCreated { name: String, module: String, result: Result<String, String> },
    Show(Dialog),
    Said(Result<String, String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Name,
    Module,
    Activity,
    Role,
    Modified,
}

pub struct App {
    pub settings: Settings,
    pub semesters: Vec<PathBuf>,
    pub semester: Option<Semester>,

    pub query_text: String,
    /// The last query that could be read. Filtering keeps using it while the text has a mistake.
    pub query: Option<Expr>,
    pub query_error: Option<String>,
    pub switch: Mode,

    pub selected: BTreeSet<Id>,
    pub anchor: Option<Id>,
    pub scroll_to: Option<Id>,
    pub sort: (Column, bool),
    pub inputs: HashMap<&'static str, String>,
    pub repo_status: HashMap<String, Status>,

    pub dialog: Option<Dialog>,
    queue: VecDeque<Dialog>,
    pub message: Option<(String, bool)>,
    pub busy: Vec<String>,

    ctx: egui::Context,
    tx: Sender<(Option<String>, Msg)>,
    rx: Receiver<(Option<String>, Msg)>,
    /// Goes up with every change made here, so a scan that began earlier is ignored.
    generation: u64,
    scanning: bool,
    last_scan: Instant,
    was_focused: bool,
    obsidian_config: Option<PathBuf>,
    obsidian_running: fn() -> bool,
    /// Replaced in tests, which must not create real repos.
    create_repo: fn(&str, bool) -> Result<String, String>,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut app = Self::with(ctx, Settings::load(), obsidian::config_path());
        if let Some(dir) = app.settings.last_semester.clone().filter(|d| Store::new(d, &settings::backups()).exists()) {
            app.open_semester(&dir);
        }
        app
    }

    fn with(ctx: &egui::Context, settings: Settings, obsidian_config: Option<PathBuf>) -> Self {
        let (tx, rx) = channel();
        App {
            semesters: settings.semesters(),
            settings,
            semester: None,
            query_text: String::new(),
            query: None,
            query_error: None,
            switch: Mode::And,
            selected: BTreeSet::new(),
            anchor: None,
            scroll_to: None,
            sort: (Column::Name, true),
            inputs: HashMap::new(),
            repo_status: HashMap::new(),
            dialog: None,
            queue: VecDeque::new(),
            message: None,
            busy: Vec::new(),
            ctx: ctx.clone(),
            tx,
            rx,
            generation: 0,
            scanning: false,
            last_scan: Instant::now(),
            was_focused: true,
            obsidian_config,
            obsidian_running: obsidian::is_running,
            create_repo: crate::github::create,
        }
    }

    // ---- Messages and background work ----

    pub fn say(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), false));
    }

    pub fn fail(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), true));
    }

    fn report(&mut self, r: Result<String, String>) {
        match r {
            Ok(t) => self.say(t),
            Err(e) => self.fail(e),
        }
    }

    pub fn show(&mut self, d: Dialog) {
        if self.dialog.is_none() {
            self.dialog = Some(d);
        } else {
            self.queue.push_back(d);
        }
    }

    pub fn next_dialog(&mut self) {
        if self.dialog.is_none() {
            self.dialog = self.queue.pop_front();
        }
    }

    /// Puts a dialog back after drawing it. One opened meanwhile waits its turn.
    pub fn keep_dialog(&mut self, d: Dialog) {
        if let Some(newer) = self.dialog.replace(d) {
            self.queue.push_front(newer);
        }
    }

    /// Runs slow work off the window's thread. `label` is shown while it runs.
    fn run(&mut self, label: Option<&str>, work: impl FnOnce() -> Msg + Send + 'static) {
        let label = label.map(str::to_owned);
        self.busy.extend(label.clone());
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((label, work()));
            ctx.request_repaint();
        });
    }

    fn receive(&mut self) {
        while let Ok((label, msg)) = self.rx.try_recv() {
            if let Some(l) = label
                && let Some(i) = self.busy.iter().position(|b| *b == l)
            {
                self.busy.remove(i);
            }
            match msg {
                Msg::Scanned { generation, scan } => {
                    self.scanning = false;
                    if generation == self.generation {
                        self.apply(*scan);
                    } else {
                        self.rescan();
                    }
                }
                Msg::Added { failed, names } => self.added(failed, names),
                Msg::Links { name, notes } => {
                    if let Some(Dialog::Rename { id, links, .. }) = &mut self.dialog
                        && id.0 == name
                    {
                        *links = Some(notes);
                    }
                }
                Msg::RepoStatus(s) => self.repo_status = s,
                Msg::RepoCreated { name, module, result } => self.repo_created(name, module, result),
                Msg::Show(d) => self.show(d),
                Msg::Said(r) => {
                    self.report(r);
                    self.changed();
                    self.check_repos();
                }
            }
        }
    }

    /// Called every frame before drawing.
    pub fn tick(&mut self) {
        self.receive();
        let focused = self.ctx.input(|i| i.focused);
        let returned = focused && !self.was_focused;
        self.was_focused = focused;
        let wait = Duration::from_secs(if focused { 3 } else { 15 });
        if returned || self.last_scan.elapsed() >= wait {
            self.rescan();
        }
        if returned {
            self.check_repos();
        }
        self.wait_for_obsidian();
        self.ctx.request_repaint_after(Duration::from_secs(1));
    }

    // ---- Semester ----

    /// Opens a folder, asking first if it has never been managed.
    pub fn choose_semester(&mut self, dir: &Path) {
        if Store::new(dir, &settings::backups()).exists() {
            return self.open_semester(dir);
        }
        match scan::read_dir(dir) {
            Ok(entries) => {
                let images = obsidian::attachments(dir);
                let seen: Vec<_> = entries.iter().filter(|e| !scan::is_hidden(&e.name, images.as_deref())).collect();
                let folders = seen.iter().filter(|e| e.is_dir).count();
                self.show(Dialog::Manage { dir: dir.to_owned(), files: seen.len() - folders, folders });
            }
            Err(e) => self.fail(format!("{} could not be read: {e}", dir.display())),
        }
    }

    pub fn start_managing(&mut self, dir: &Path) {
        match Store::new(dir, &settings::backups()).create(&folder_name(dir)) {
            Ok(_) => self.open_semester(dir),
            Err(e) => self.fail(e.to_string()),
        }
    }

    pub fn open_semester(&mut self, dir: &Path) {
        self.close_semester();
        let store = Store::new(dir, &settings::backups());
        let first = scan(&store);
        self.semester = Some(Semester {
            meta: Meta { version: 1, semester: folder_name(dir), items: BTreeMap::new(), extra: Default::default() },
            store,
            disk: Vec::new(),
            rows: Vec::new(),
            attachments: None,
            conflicts: 0,
            error: None,
        });
        self.apply(first);
        self.settings.last_semester = Some(dir.to_owned());
        self.save_settings();
        self.semesters = self.settings.semesters();
        self.check_repos();
    }

    /// Saves the latest file sizes and times, so files renamed while the app is closed are recognized.
    pub fn close_semester(&mut self) {
        if let Some(s) = self.semester.take()
            && s.error.is_none()
        {
            let _ = s.store.update(|m| scan::refresh_fingerprints(m, &s.disk));
        }
        self.generation += 1;
        self.selected.clear();
        self.anchor = None;
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.fail(format!("Settings could not be saved: {e}"));
        }
    }

    pub fn rescan(&mut self) {
        self.last_scan = Instant::now();
        if self.scanning {
            return;
        }
        let Some(s) = &self.semester else { return };
        let (store, generation) = (s.store.clone(), self.generation);
        self.scanning = true;
        self.run(None, move || Msg::Scanned { generation, scan: Box::new(scan(&store)) });
    }

    /// Call after changing anything on disk.
    fn changed(&mut self) {
        self.generation += 1;
        self.rescan();
    }

    fn apply(&mut self, new: Scan) {
        let Some(s) = &mut self.semester else { return };
        let disk = match new.disk {
            Ok(d) => d,
            // Drive may be offline. Keep showing the last known list.
            Err(e) => return self.fail(e),
        };
        let mut note = None;
        match new.meta {
            Ok(mut meta) => {
                let mut known = meta.clone();
                scan::refresh_fingerprints(&mut known, &s.disk);
                let renamed = scan::renames(&known, &disk);
                if !renamed.is_empty() {
                    let done = s.store.update(|m| {
                        for (old, new) in &renamed {
                            scan::rename_entry(m, old, new);
                        }
                        scan::refresh_fingerprints(m, &disk);
                    });
                    match done {
                        Ok((m, ())) => {
                            meta = m;
                            let (old, new) = &renamed[0];
                            note = Some(match renamed.len() {
                                1 => format!("{old} was renamed to {new}. Its tags moved with it"),
                                n => format!("{n} files were renamed elsewhere. Their tags moved with them"),
                            });
                        }
                        Err(e) => s.error = Some(e),
                    }
                }
                s.meta = meta;
                s.error = None;
            }
            Err(e) => s.error = Some(e),
        }
        s.disk = disk;
        s.attachments = new.attachments;
        s.conflicts = new.conflicts;
        // A link that arrived just now, here or from another computer.
        let new_link = s.meta.items.values().filter_map(|i| i.url.as_ref()).any(|u| !self.repo_status.contains_key(u));
        self.rebuild();
        if new_link {
            self.check_repos();
        }
        if let Some(n) = note {
            self.say(n);
        }
    }

    pub fn rebuild(&mut self) {
        let Some(s) = &mut self.semester else { return };
        s.rows = scan::rows(&s.meta, &s.disk, s.attachments.as_deref(), self.settings.show_hidden);
        let alive: BTreeSet<Id> = s.rows.iter().map(id).collect();
        self.selected.retain(|i| alive.contains(i));
    }

    /// Every change to the tags goes through here.
    fn edit(&mut self, change: impl FnOnce(&mut Meta)) -> bool {
        let Some(s) = &mut self.semester else { return false };
        let result = s.store.update(|m| {
            change(m);
            scan::refresh_fingerprints(m, &s.disk);
        });
        self.generation += 1;
        match result {
            Ok((meta, ())) => {
                s.meta = meta;
                s.error = None;
                self.rebuild();
                true
            }
            Err(e) => {
                let text = format!("Nothing was saved. {e}");
                s.error = Some(e);
                self.fail(text);
                false
            }
        }
    }

    pub fn recover(&mut self) {
        let Some(s) = &mut self.semester else { return };
        match s.store.restore() {
            Ok(_) => self.say("Tags were restored from this computer's backup"),
            Err(e) => self.fail(e.to_string()),
        }
        self.changed();
    }

    pub fn merge(&mut self) {
        let Some(s) = &mut self.semester else { return };
        match s.store.merge_conflicts() {
            Ok(_) => self.say("The two versions were merged"),
            Err(e) => self.fail(e.to_string()),
        }
        self.changed();
    }

    // ---- Tags ----

    pub fn selected_rows(&self) -> Vec<&Row> {
        self.semester.iter().flat_map(|s| &s.rows).filter(|r| self.selected.contains(&id(r))).collect()
    }

    pub fn edit_selected(&mut self, change: impl Fn(&str, &mut Tags)) {
        let targets: Vec<(Id, Kind)> = self.selected_rows().iter().map(|r| (id(r), r.kind)).collect();
        let mut clash = None;
        self.edit(|m| {
            for ((name, _), kind) in targets {
                let item = m.items.entry(name.clone()).or_insert_with(|| Item::new(kind));
                if (item.kind == Kind::Repo) != (kind == Kind::Repo) {
                    clash = Some(name);
                    continue;
                }
                item.kind = kind;
                change(&name, &mut item.tags);
                item.edited = Some(clock::now());
            }
        });
        if let Some(n) = clash {
            self.fail(format!("A repo link is already called {n}. Rename one of them to tag this one"));
        }
    }

    /// Values already used in a category, most used first.
    pub fn known_values(&self, key: &str) -> Vec<String> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for v in self.semester.iter().flat_map(|s| &s.rows).filter_map(|r| r.tags.get(key)).flatten() {
            *counts.entry(v).or_default() += 1;
        }
        let mut v: Vec<_> = counts.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        v.into_iter().map(|(v, _)| v.to_owned()).collect()
    }

    // ---- Filtering ----

    pub fn query_typed(&mut self) {
        match query::parse(&self.query_text) {
            Ok(q) => {
                self.query_error = None;
                self.switch = query::mode(&q).unwrap_or(self.switch);
                self.query = q;
                self.deselect_hidden();
            }
            Err(e) => self.query_error = Some(e),
        }
    }

    /// Changes must never reach files the filter just hid. This runs only when the filter changes,
    /// so a file that stops matching because it was tagged stays open in the tag editor.
    fn deselect_hidden(&mut self) {
        let shown: BTreeSet<Id> = self.visible().into_iter().map(id).collect();
        self.selected.retain(|i| shown.contains(i));
    }

    fn set_query(&mut self, q: Option<Expr>) {
        self.switch = query::mode(&q).unwrap_or(self.switch);
        self.query_text = query::print(&q);
        self.query = q;
        self.query_error = None;
        self.deselect_hidden();
    }

    pub fn toggle_filter(&mut self, key: &str, value: &str, on: bool) {
        let q = query::set_tick(self.query.take(), key, value, on, self.switch);
        self.set_query(q);
    }

    pub fn flip_switch(&mut self, to: Mode) {
        self.switch = to;
        let q = query::set_mode(self.query.take(), to);
        self.set_query(q);
    }

    pub fn clear_query(&mut self) {
        self.set_query(None);
    }

    /// Rows that pass the filter, in table order.
    pub fn visible(&self) -> Vec<&Row> {
        let mut rows: Vec<&Row> = self
            .semester
            .iter()
            .flat_map(|s| &s.rows)
            .filter(|r| self.query.as_ref().is_none_or(|q| q.matches(&r.subject())))
            .collect();
        let first = |r: &Row, k: &str| r.tags.get(k).map(|v| v.iter().cloned().collect::<Vec<_>>().join(" "));
        let (column, up) = self.sort;
        rows.sort_by(|a, b| {
            let by_tag = |k: &str| {
                let (x, y) = (first(a, k), first(b, k));
                // Untagged rows go last.
                x.is_none().cmp(&y.is_none()).then(x.cmp(&y))
            };
            let order = match column {
                Column::Name => std::cmp::Ordering::Equal,
                Column::Module => by_tag("module"),
                Column::Activity => by_tag("activity"),
                Column::Role => by_tag("role"),
                Column::Modified => a.modified.cmp(&b.modified),
            };
            let order = order.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            if up { order } else { order.reverse() }
        });
        rows
    }

    // ---- Adding ----

    pub fn dropped(&mut self, paths: Vec<PathBuf>) {
        let Some(dir) = self.semester.as_ref().map(|s| s.store.dir.clone()) else {
            return self.fail("Open a semester before adding files");
        };
        let mut files = Vec::new();
        for p in paths {
            if p.parent().is_some_and(|x| x == dir) {
                self.say(format!("{} is already in this semester", folder_name(&p)));
            } else if p.join(".git").exists() {
                self.run(Some("Reading the repo"), move || Msg::Show(repo_dialog(&p)));
            } else {
                files.push(self.new_file(p));
            }
        }
        if !files.is_empty() {
            let transfer = self.settings.transfer;
            self.show(Dialog::AddFiles { files, transfer, working: false });
        }
    }

    fn new_file(&self, source: PathBuf) -> NewFile {
        let original = folder_name(&source);
        let is_dir = source.is_dir();
        let ext = if is_dir { "" } else { naming::split_ext(&original).1 }.to_lowercase();
        let (prefix, title) = naming::guess(if is_dir { &original } else { naming::split_ext(&original).0 });
        // With one module selected or filtered, new files most likely belong to it.
        let nearby = || {
            let rows = self.selected_rows();
            let used: BTreeSet<&String> = rows.iter().filter_map(|r| r.tags.get("module")).flatten().collect();
            (used.len() == 1).then(|| used.into_iter().next().cloned()).flatten()
        };
        let inside = if is_dir { ops::repos_inside(&source) } else { Vec::new() };
        NewFile {
            keep_name: is_dir,
            prefix: prefix.or_else(nearby).unwrap_or_default(),
            title,
            ext,
            original,
            error: None,
            warning: inside
                .first()
                .map(|p| format!("Contains a git repo ({}). Consider adding that as a link instead", folder_name(p))),
            source,
        }
    }

    pub fn add_files(&mut self, files: &[NewFile], transfer: Transfer) {
        let Some(s) = &self.semester else { return };
        self.settings.transfer = transfer;
        let store = s.store.clone();
        let jobs: Vec<_> = files.iter().map(|f| (f.source.clone(), f.name(), f.tags())).collect();
        self.save_settings();
        self.run(Some("Adding files"), move || {
            let (mut failed, mut names) = (Vec::new(), Vec::new());
            let mut tagged = Vec::new();
            for (source, name, tags) in jobs {
                let is_dir = source.is_dir();
                match ops::bring_in(&source, &store.dir, &name, transfer) {
                    Ok(()) => {
                        let mut item = Item::new(if is_dir { Kind::Folder } else { Kind::File });
                        item.tags = tags;
                        item.edited = Some(clock::now());
                        tagged.push((name.clone(), item));
                        names.push(name);
                    }
                    Err(e) => failed.push((source, e)),
                }
            }
            // If this fails the files are still there, only untagged, and the next scan shows the reason.
            let _ = store.update(|m| {
                for (name, item) in tagged {
                    m.items.entry(name).or_insert(item);
                }
                if let Ok(disk) = scan::read_dir(&store.dir) {
                    scan::refresh_fingerprints(m, &disk);
                }
            });
            Msg::Added { failed, names }
        });
    }

    fn added(&mut self, failed: Vec<(PathBuf, String)>, names: Vec<String>) {
        if let Some(Dialog::AddFiles { files, working, .. }) = &mut self.dialog {
            *working = false;
            files.retain_mut(|f| match failed.iter().find(|(p, _)| *p == f.source) {
                Some((_, e)) => {
                    f.error = Some(e.clone());
                    true
                }
                None => false,
            });
            if files.is_empty() {
                self.dialog = None;
            }
        }
        if !names.is_empty() {
            self.say(match &names[..] {
                [one] => format!("Added {one}"),
                many => format!("Added {} items", many.len()),
            });
            // Refresh at once so the new files are selected and ready to tag.
            self.generation += 1;
            if let Some(s) = &self.semester {
                let now = scan(&s.store);
                self.apply(now);
            }
            self.scroll_to = names.first().map(|n| (n.clone(), false));
            self.selected = names.into_iter().map(|n| (n, false)).collect();
            self.rebuild();
        }
    }

    /// Creates a repo on GitHub. Its dialog stays open until the answer arrives.
    pub fn new_repo(&mut self, name: &str, module: &str, private: bool) -> Result<(), String> {
        let name = name.trim().to_owned();
        if let Some(p) = crate::github::problem(&name) {
            return Err(p);
        }
        // Checked first, so no repo is created that could not be saved here.
        self.name_is_free(&name)?;
        let (module, create) = (module.to_owned(), self.create_repo);
        self.run(Some("Creating the repo"), move || {
            let result = create(&name, private);
            Msg::RepoCreated { name, module, result }
        });
        Ok(())
    }

    fn repo_created(&mut self, name: String, module: String, result: Result<String, String>) {
        match result {
            Ok(url) => {
                self.dialog = None;
                match self.add_repo(&url, &name, &module) {
                    Ok(()) => self.open_repo(&(name, true), OpenWith::Editor),
                    Err(e) => self.fail(format!("{url} was created, but its link was not saved. {e}")),
                }
            }
            Err(e) => {
                if let Some(Dialog::NewRepo { working, error, .. }) = &mut self.dialog {
                    *working = false;
                    *error = Some(e);
                }
            }
        }
    }

    fn name_is_free(&self, name: &str) -> Result<(), String> {
        let Some(s) = &self.semester else { return Err("Open a semester first".into()) };
        if s.meta.items.contains_key(name) || s.disk.iter().any(|e| e.name.eq_ignore_ascii_case(name)) {
            return Err(format!("There is already something called {name}"));
        }
        Ok(())
    }

    pub fn add_repo(&mut self, url: &str, name: &str, module: &str) -> Result<(), String> {
        let url = repos::clean_url(url)?;
        let name = name.trim().to_owned();
        let name = if name.is_empty() { repos::repo_name(&url) } else { name };
        self.name_is_free(&name)?;
        let mut item = Item::new(Kind::Repo);
        item.url = Some(url);
        item.edited = Some(clock::now());
        if !module.trim().is_empty() {
            model::add(&mut item.tags, "scope", "module");
            model::add(&mut item.tags, "module", &module.trim().to_uppercase());
        }
        let key = name.clone();
        if !self.edit(move |m| {
            m.items.entry(key).or_insert(item);
        }) {
            return Err("The link could not be saved".into());
        }
        self.selected = [(name.clone(), true)].into();
        self.scroll_to = Some((name, true));
        self.check_repos();
        Ok(())
    }

    // ---- Renaming, removing, relinking ----

    pub fn ask_rename(&mut self, target: Id) {
        if let Some(s) = &self.semester {
            let (dir, name) = (s.store.dir.clone(), target.0.clone());
            let is_repo = target.1;
            self.show(Dialog::Rename { text: name.clone(), id: target, links: is_repo.then(Vec::new), error: None });
            if !is_repo {
                self.run(None, move || Msg::Links { notes: ops::notes_linking_to(&dir, &name), name });
            }
        }
    }

    pub fn rename(&mut self, target: &Id, new: &str) -> Result<(), String> {
        let (old, is_repo) = target;
        let new = new.trim();
        if new == old {
            return Ok(());
        }
        let Some(s) = &self.semester else { return Ok(()) };
        if let Some(p) = naming::problem(new) {
            return Err(p);
        }
        if s.meta.items.contains_key(new) {
            return Err(format!("{new} already has tags of its own"));
        }
        let dir = s.store.dir.clone();
        if !is_repo {
            ops::rename(&dir, old, new)?;
        } else if s.disk.iter().any(|e| e.name.eq_ignore_ascii_case(new)) {
            return Err(format!("There is already something called {new}"));
        }
        let saved = self.edit(|m| {
            scan::rename_entry(m, old, new);
        });
        if !saved && !is_repo {
            // Keep the file and its tags under the same name.
            let _ = ops::rename(&dir, new, old);
            return Err("The tags could not be saved, so the file keeps its name".into());
        }
        self.selected = [(new.to_owned(), *is_repo)].into();
        self.scroll_to = self.selected.first().cloned();
        if let Some(s) = &self.semester {
            let now = scan(&s.store);
            self.apply(now);
            self.selected = [(new.to_owned(), *is_repo)].into();
        }
        Ok(())
    }

    /// Files go to the Recycle Bin. For links and missing files there is only an entry to remove.
    pub fn remove(&mut self, ids: &[Id]) {
        let Some(s) = &self.semester else { return };
        let dir = s.store.dir.clone();
        let mut gone = Vec::new();
        let mut error = None;
        for i in ids {
            let on_disk = !i.1 && dir.join(&i.0).exists();
            match if on_disk { ops::recycle(&dir.join(&i.0)) } else { Ok(()) } {
                Ok(()) => gone.push(i.clone()),
                Err(e) => error = Some(e),
            }
        }
        let count = gone.len();
        self.edit(|m| {
            for (name, is_repo) in &gone {
                if m.items.get(name).is_some_and(|i| (i.kind == Kind::Repo) == *is_repo) {
                    m.items.remove(name);
                }
            }
        });
        self.changed();
        match error {
            Some(e) => self.fail(e),
            None => self.say(format!("Removed {count} item{}", if count == 1 { "" } else { "s" })),
        }
    }

    pub fn relink(&mut self, old: &str, new: &str) {
        let mut done = false;
        self.edit(|m| {
            // An entry without tags is only a leftover.
            if m.items.get(new).is_some_and(|i| i.kind != Kind::Repo && i.tags.is_empty()) {
                m.items.remove(new);
            }
            done = scan::rename_entry(m, old, new);
        });
        if done {
            self.selected = [(new.to_owned(), false)].into();
            self.say(format!("The tags of {old} are now on {new}"));
        } else {
            self.fail(format!("{new} already has tags of its own"));
        }
    }

    // ---- Opening ----

    pub fn open_item(&mut self, target: &Id) {
        let Some(s) = &self.semester else { return };
        let Some(row) = s.rows.iter().find(|r| id(r) == *target) else { return };
        if row.missing {
            let text = format!("{} is not in the folder right now", row.name);
            return self.fail(text);
        }
        match row.kind {
            Kind::Repo => self.open_repo(target, OpenWith::Editor),
            Kind::File if obsidian::opens(&row.name) => {
                let name = row.name.clone();
                self.open_in_obsidian(Some(name));
            }
            _ => self.open_default(target),
        }
    }

    pub fn open_default(&mut self, target: &Id) {
        let Some(s) = &self.semester else { return };
        let path = s.store.dir.join(&target.0);
        if let Err(e) = launch(&path) {
            self.fail(format!("{} could not be opened: {e}", target.0));
        }
    }

    pub fn reveal(&mut self, target: &Id) {
        if target.1 {
            return self.open_repo(target, OpenWith::Explorer);
        }
        let Some(s) = &self.semester else { return };
        if let Err(e) = opener::reveal(s.store.dir.join(&target.0)) {
            self.fail(format!("{} could not be shown: {e}", target.0));
        }
    }

    /// Clones first if needed.
    pub fn open_repo(&mut self, target: &Id, with: OpenWith) {
        let Some(url) = self.semester.as_ref().and_then(|s| s.meta.items.get(&target.0)).and_then(|i| i.url.clone())
        else {
            return self.fail(format!("{} has no link", target.0));
        };
        let label = format!("Opening {}", target.0);
        if self.busy.contains(&label) {
            return;
        }
        let (base, editor) = (self.settings.repos_dir.clone(), self.settings.editor.clone());
        self.run(Some(&label), move || {
            let cloned = !repos::clone_dir(&base, &url).1;
            let result = repos::clone(&base, &url).and_then(|dir| {
                match with {
                    OpenWith::Editor => repos::open_in_editor(&editor, &dir)?,
                    OpenWith::Explorer => opener::open(&dir).map_err(|e| e.to_string())?,
                }
                Ok(format!("{} {}", if cloned { "Cloned to" } else { "Opened" }, dir.display()))
            });
            Msg::Said(result)
        });
    }

    pub fn check_repos(&mut self) {
        let Some(s) = &self.semester else { return };
        let urls: Vec<String> = s.meta.items.values().filter_map(|i| i.url.clone()).collect();
        if urls.is_empty() {
            return;
        }
        let base = self.settings.repos_dir.clone();
        self.run(None, move || {
            let status = |url: &String| match repos::clone_dir(&base, url) {
                (dir, true) => repos::status(&dir),
                _ => Status::NotCloned,
            };
            Msg::RepoStatus(urls.iter().map(|u| (u.clone(), status(u))).collect())
        });
    }

    pub fn replace_repo(&mut self, name: &str) {
        let Some(s) = &self.semester else { return };
        let (store, base, name) = (s.store.clone(), self.settings.repos_dir.clone(), name.to_owned());
        self.run(Some("Moving the repo"), move || {
            let save = |url: &str| {
                store
                    .update(|m| {
                        let item = m.items.entry(name.clone()).or_insert_with(|| Item::new(Kind::Repo));
                        item.kind = Kind::Repo;
                        item.url = Some(url.to_owned());
                        (item.size, item.modified) = (None, None);
                        item.edited = Some(clock::now());
                    })
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            };
            let done = repos::replace_with_link(&store.dir.join(&name), &base, save);
            Msg::Said(done.map(|_| format!("{name} is now a link. The repo is in {}", base.display())))
        });
    }

    // ---- Obsidian ----

    fn vault(&self) -> Option<Vault> {
        obsidian::find_vault(self.obsidian_config.as_deref()?, &self.semester.as_ref()?.store.dir)
    }

    pub fn open_in_obsidian(&mut self, file: Option<String>) {
        if let Some(v) = self.vault() {
            return self.follow(&v, file.as_deref());
        }
        if (self.obsidian_running)() {
            self.show(Dialog::Vault { file, checked: Instant::now(), closed: false });
        } else {
            self.register_vault(file);
        }
    }

    fn follow(&mut self, v: &Vault, file: Option<&str>) {
        let link = file.map_or_else(|| obsidian::vault_link(v), |f| obsidian::file_link(v, f));
        if let Err(e) = launch(&link) {
            self.fail(format!("Obsidian could not be opened: {e}"));
        }
    }

    fn register_vault(&mut self, file: Option<String>) {
        let (Some(config), Some(s)) = (self.obsidian_config.clone(), &self.semester) else { return };
        let dir = s.store.dir.clone();
        match obsidian::register(&config, &dir) {
            Ok(v) => {
                self.say(format!("{} was added to Obsidian", folder_name(&dir)));
                self.follow(&v, file.as_deref());
            }
            Err(e) => {
                self.ctx.copy_text(dir.display().to_string());
                let _ = launch(obsidian::CHOOSE_VAULT);
                self.fail(format!(
                    "{e}. In Obsidian, choose \"Open folder as vault\" and paste the folder path, which is now copied"
                ));
            }
        }
    }

    /// Obsidian saves its vault list while closing, so one more check passes before it is edited.
    fn wait_for_obsidian(&mut self) {
        let Some(Dialog::Vault { file, checked, closed }) = &mut self.dialog else { return };
        if checked.elapsed() < Duration::from_secs(1) {
            return;
        }
        *checked = Instant::now();
        if (self.obsidian_running)() {
            *closed = false;
        } else if *closed {
            let file = file.take();
            self.dialog = None;
            self.open_in_obsidian(file);
        } else {
            *closed = true;
        }
    }
}

/// Opens a file with its default app, or a link with the app that handles it.
#[cfg(not(test))]
fn launch(target: impl AsRef<std::ffi::OsStr>) -> Result<(), opener::OpenError> {
    opener::open(target)
}

/// Tests only note what would have been opened.
#[cfg(test)]
fn launch(target: impl AsRef<std::ffi::OsStr>) -> Result<(), opener::OpenError> {
    tests::LAUNCHED.with_borrow_mut(|l| l.push(target.as_ref().to_string_lossy().into_owned()));
    Ok(())
}

fn repo_dialog(path: &Path) -> Dialog {
    let found = repos::remote(path).and_then(|r| repos::clean_url(&r));
    let note = match repos::status(path) {
        Status::Local { .. } => Some(
            "This copy has work that was never pushed. The link won't include it. The copy itself stays where it is"
                .to_owned(),
        ),
        _ => Some("Only the link is saved. The folder you dropped stays where it is".to_owned()),
    };
    let (url, error) = match found {
        Ok(u) => (u, None),
        Err(e) => (String::new(), Some(e)),
    };
    let name = if url.is_empty() { folder_name(path) } else { repos::repo_name(&url) };
    Dialog::AddRepo { module: naming::guess(&name).0.unwrap_or_default(), url, name, note, error }
}

impl eframe::App for App {
    fn logic(&mut self, _ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        crate::ui::draw(self, ui);
    }

    fn on_exit(&mut self) {
        self.close_semester();
    }
}

#[cfg(test)]
mod tests;
