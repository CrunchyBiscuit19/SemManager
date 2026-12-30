//! The list of files, folders and repo links.

use eframe::egui::{self, Align, Layout, RichText, Sense, Ui};
use egui_extras::{Column as Col, TableBuilder};

use super::{icon, warn_color};
use crate::app::{App, Column, Dialog, Id, OpenWith, id};
use crate::clock;
use crate::model::{Kind, missing_required};
use crate::obsidian;
use crate::scan::Row;

const COLUMNS: [(Column, &str); 5] = [
    (Column::Name, "Name"),
    (Column::Module, "Module"),
    (Column::Activity, "Activity"),
    (Column::Role, "Role"),
    (Column::Modified, "Modified"),
];

pub fn draw(app: &mut App, ui: &mut Ui) {
    let rows: Vec<Row> = app.visible().into_iter().cloned().collect();
    if rows.is_empty() {
        let empty = app.semester.as_ref().is_none_or(|s| s.rows.is_empty());
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            ui.label(if empty { "Drag files here to add them" } else { "Nothing matches this filter" });
        });
        return;
    }

    let mut table = TableBuilder::new(ui)
        .striped(true)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .auto_shrink(false)
        .column(Col::remainder().at_least(200.0).clip(true).resizable(true))
        .column(Col::initial(72.0).at_least(50.0).clip(true).resizable(true))
        .column(Col::initial(82.0).at_least(50.0).clip(true).resizable(true))
        .column(Col::initial(100.0).at_least(50.0).clip(true).resizable(true))
        .column(Col::initial(120.0).at_least(60.0).clip(true));
    if let Some(target) = app.scroll_to.take()
        && let Some(i) = rows.iter().position(|r| id(r) == target)
    {
        table = table.scroll_to_row(i, None);
    }

    let (mut clicked, mut opened, mut context) = (None, None, None);
    table
        .header(24.0, |mut header| {
            for (column, title) in COLUMNS {
                header.col(|ui| {
                    let (current, up) = app.sort;
                    let arrow = if current != column { "" } else if up { "  ▲" } else { "  ▼" };
                    let button = egui::Button::new(RichText::new(format!("{title}{arrow}")).strong()).frame(false);
                    if ui.add(button).clicked() {
                        app.sort = (column, if current == column { !up } else { column != Column::Modified });
                    }
                });
            }
        })
        .body(|body| {
            body.rows(24.0, rows.len(), |mut line| {
                let i = line.index();
                let r = &rows[i];
                line.set_selected(app.selected.contains(&id(r)));
                line.col(|ui| name_cell(app, ui, r));
                for key in ["module", "activity", "role"] {
                    line.col(|ui| {
                        let text = r.tags.get(key).map(|v| v.iter().cloned().collect::<Vec<_>>().join(", "));
                        if let Some(t) = text.filter(|t| !t.is_empty()) {
                            label(ui, RichText::new(t));
                        } else if missing_required(&r.tags).contains(&key) {
                            label(ui, RichText::new("needed").color(warn_color(ui)).italics());
                        }
                    });
                }
                line.col(|ui| {
                    label(ui, RichText::new(r.modified.map(clock::display).unwrap_or_default()).weak());
                });
                let response = line.response();
                if response.clicked() {
                    clicked = Some(i);
                }
                if response.double_clicked() {
                    opened = Some(i);
                }
                if response.secondary_clicked() {
                    context = Some(i);
                }
                response.context_menu(|ui| menu(app, ui, r));
            });
        });

    if let Some(i) = context
        && !app.selected.contains(&id(&rows[i]))
    {
        app.selected = [id(&rows[i])].into();
        app.anchor = Some(id(&rows[i]));
    }
    if let Some(i) = clicked {
        ui.ctx().memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        select(app, &rows, i, ui.input(|x| x.modifiers));
    }
    if let Some(i) = opened {
        app.open_item(&id(&rows[i]));
    }
}

/// Text that lets clicks through to the row.
fn label(ui: &mut Ui, text: RichText) {
    ui.add(egui::Label::new(text).truncate().selectable(false));
}

fn name_cell(app: &App, ui: &mut Ui, r: &Row) {
    label(ui, RichText::new(icon(r.kind)));
    let mut note = None;
    if r.missing {
        note = Some("missing".to_owned());
    } else if r.is_repo_folder {
        note = Some("git repo".to_owned());
    } else if let Some(url) = &r.url {
        note = app.repo_status.get(url).map(|s| s.text().to_lowercase());
    }
    if let Some(n) = note {
        let quiet = n == "cloned" || n == "not cloned";
        let text = RichText::new(n).small();
        label(ui, if quiet { text.weak() } else { text.color(warn_color(ui)) });
    }
    let text = RichText::new(&r.name);
    label(ui, if r.missing { text.weak().strikethrough() } else { text });
}

fn select(app: &mut App, rows: &[Row], i: usize, m: egui::Modifiers) {
    let this = id(&rows[i]);
    let from = app.anchor.as_ref().and_then(|a| rows.iter().position(|r| id(r) == *a));
    if m.shift
        && let Some(from) = from
    {
        if !m.command {
            app.selected.clear();
        }
        app.selected.extend(rows[from.min(i)..=from.max(i)].iter().map(id));
        return;
    }
    if m.command {
        if !app.selected.remove(&this) {
            app.selected.insert(this.clone());
        }
    } else {
        app.selected = [this.clone()].into();
    }
    app.anchor = Some(this);
}

pub fn rename_or_relink(app: &mut App, target: &Id) {
    let missing = app.selected_rows().iter().any(|r| r.missing && id(r) == *target);
    if missing {
        app.show(Dialog::Relink { old: target.0.clone() });
    } else {
        app.ask_rename(target.clone());
    }
}

fn menu(app: &mut App, ui: &mut Ui, r: &Row) {
    let target = id(r);
    let many = app.selected.len() > 1 && app.selected.contains(&target);
    if !many {
        actions(app, ui, r);
        ui.separator();
    }
    let what = if many { format!("Remove {} items…", app.selected.len()) } else { "Remove…".to_owned() };
    if ui.button(what).clicked() {
        ui.close();
        let ids = if many { app.selected.iter().cloned().collect() } else { vec![target] };
        app.show(Dialog::Remove { ids });
    }
}

/// What can be done with one item. Shared by the right-click menu and the panel on the right.
pub fn actions(app: &mut App, ui: &mut Ui, r: &Row) {
    let target = id(r);
    let button = |ui: &mut Ui, text: &str| {
        let clicked = ui.button(text).clicked();
        if clicked {
            ui.close();
        }
        clicked
    };
    if r.missing {
        if button(ui, "Find the file…") {
            app.show(Dialog::Relink { old: r.name.clone() });
        }
        return;
    }
    match r.kind {
        Kind::Repo => {
            if button(ui, "Open in editor") {
                app.open_repo(&target, OpenWith::Editor);
            }
            if button(ui, "Show in Explorer") {
                app.open_repo(&target, OpenWith::Explorer);
            }
            if button(ui, "Copy link") {
                ui.ctx().copy_text(r.url.clone().unwrap_or_default());
            }
        }
        _ => {
            let in_obsidian = r.kind == Kind::File && obsidian::opens(&r.name);
            if in_obsidian && button(ui, "Open in Obsidian") {
                app.open_in_obsidian(Some(r.name.clone()));
            }
            if button(ui, if in_obsidian { "Open in default app" } else { "Open" }) {
                app.open_default(&target);
            }
            if button(ui, "Show in Explorer") {
                app.reveal(&target);
            }
            if r.is_repo_folder && button(ui, "Replace with link…") {
                app.show(Dialog::ReplaceRepo { name: r.name.clone() });
            }
        }
    }
    if button(ui, "Rename…") {
        app.ask_rename(target);
    }
}
