//! Everything that opens on top of the window.

use std::path::Path;

use eframe::egui::{self, Button, Grid, Key, Modal, RichText, ScrollArea, TextEdit, Ui};

use super::{icon, warn_color};
use crate::app::{App, Dialog, Id, NewFile};
use crate::model::Kind;
use crate::naming;
use crate::ops::Transfer;
use crate::settings::folder_name;

/// Whether the dialog stays open.
type Stay = bool;

pub fn draw(app: &mut App, ctx: &egui::Context) {
    app.next_dialog();
    let Some(mut dialog) = app.dialog.take() else { return };
    let width: f32 = if matches!(dialog, Dialog::AddFiles { .. }) { 720.0 } else { 460.0 };
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16.0);
    let response = Modal::new(egui::Id::unique("dialog")).frame(frame).show(ctx, |ui| {
        ui.set_width(width.min(ctx.content_rect().width() - 40.0));
        contents(app, ui, &mut dialog)
    });
    let working = matches!(dialog, Dialog::AddFiles { working: true, .. } | Dialog::NewRepo { working: true, .. });
    // Clicking outside must not throw away what was typed.
    let escape = ctx.input(|i| i.key_pressed(Key::Escape));
    if response.inner && (!escape || working) {
        app.keep_dialog(dialog);
    }
}

fn contents(app: &mut App, ui: &mut Ui, dialog: &mut Dialog) -> Stay {
    match dialog {
        Dialog::AddFiles { files, transfer, working } => add_files(app, ui, files, transfer, working),
        Dialog::AddRepo { url, name, module, note, error } => {
            title(ui, "Add a git repo link");
            let mut enter = false;
            Grid::new("repo").num_columns(2).show(ui, |ui| {
                enter |= field(ui, "Link", url, "https://github.com/owner/repo", true);
                let guess = crate::repos::clean_url(url).map(|u| crate::repos::repo_name(&u)).unwrap_or_default();
                enter |= field(ui, "Name", name, &guess, false);
                enter |= field(ui, "Module", module, "CS3230", false);
            });
            ui.label(RichText::new(note.as_deref().unwrap_or("Only the link is saved in the semester folder.")).weak());
            show_error(ui, error);
            match buttons(ui, "Add", !url.trim().is_empty(), enter) {
                Choice::Yes => match app.add_repo(url, name, module) {
                    Ok(()) => false,
                    Err(e) => {
                        *error = Some(e);
                        true
                    }
                },
                c => c == Choice::Wait,
            }
        }
        Dialog::NewRepo { name, module, private, working, error } => {
            title(ui, "New git repo");
            let mut enter = false;
            ui.add_enabled_ui(!*working, |ui| {
                Grid::new("new-repo").num_columns(2).show(ui, |ui| {
                    enter |= field(ui, "Name", name, "assignment-1", true);
                    enter |= field(ui, "Module", module, "CS3230", false);
                    ui.label("Visible to");
                    ui.horizontal(|ui| {
                        ui.selectable_value(private, true, "Only you");
                        ui.selectable_value(private, false, "Everyone");
                    });
                    ui.end_row();
                });
            });
            let place = app.settings.repos_dir.display();
            ui.label(RichText::new(format!("Creates an empty repo on your GitHub account and clones it to {place}.")).weak());
            show_error(ui, error);
            if *working {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Creating. GitHub may ask you to sign in.");
                });
                return true;
            }
            match buttons(ui, "Create", !name.trim().is_empty(), enter) {
                Choice::Yes => {
                    *error = app.new_repo(name, module, *private).err();
                    *working = error.is_none();
                    true
                }
                c => c == Choice::Wait,
            }
        }
        Dialog::Rename { id, text, links, error } => rename(app, ui, id, text, links, error),
        Dialog::Remove { ids } => remove(app, ui, ids),
        Dialog::Relink { old } => relink(app, ui, old),
        Dialog::ReplaceRepo { name } => {
            title(ui, format!("Replace {name} with a link?"));
            ui.label(format!(
                "The repo moves to {}, including work that isn't pushed yet. Once the copy is checked, \
                 this one goes to the Recycle Bin.",
                app.settings.repos_dir.display()
            ));
            match buttons(ui, "Replace", true, false) {
                Choice::Yes => {
                    app.replace_repo(name);
                    false
                }
                c => c == Choice::Wait,
            }
        }
        Dialog::Manage { dir, files, folders } => {
            title(ui, format!("Manage {}?", folder_name(dir)));
            ui.label(format!(
                "It has {files} files and {folders} folders. Nothing is moved or renamed. \
                 Tags will be saved in {} inside it.",
                crate::store::META_FILE
            ));
            if *folders > 10 {
                ui.label("Each folder counts as one item. Files inside folders aren't listed.");
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            match buttons(ui, "Manage", true, enter) {
                Choice::Yes => {
                    app.start_managing(dir);
                    false
                }
                c => c == Choice::Wait,
            }
        }
        Dialog::Vault { .. } => {
            title(ui, "Close Obsidian to continue");
            ui.label(
                "This semester isn't in Obsidian's list of vaults yet, and Obsidian only accepts a change to that \
                 list while it is closed. This is needed once per semester.",
            );
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Waiting. It will reopen by itself.");
            });
            ui.add_space(8.0);
            !ui.button("Cancel").clicked()
        }
        Dialog::Settings(s) => {
            title(ui, "Settings");
            ui.label(RichText::new("These apply to this computer only.").weak());
            Grid::new("settings").num_columns(2).show(ui, |ui| {
                folder(ui, "NUS folder", &mut s.nus_dir);
                folder(ui, "Repo folder", &mut s.repos_dir);
                ui.label("Editor");
                ui.text_edit_singleline(&mut s.editor).on_hover_text("A command such as code, or a full path");
                ui.end_row();
            });
            ui.checkbox(&mut s.show_hidden, "Show hidden files");
            match buttons(ui, "Save", true, false) {
                Choice::Yes => {
                    app.settings = s.clone();
                    app.save_settings();
                    app.semesters = app.settings.semesters();
                    app.rebuild();
                    app.check_repos();
                    false
                }
                c => c == Choice::Wait,
            }
        }
    }
}

fn add_files(app: &mut App, ui: &mut Ui, files: &mut Vec<NewFile>, transfer: &mut Transfer, working: &mut bool) -> Stay {
    title(ui, if files.len() == 1 { "Add 1 item".to_owned() } else { format!("Add {} items", files.len()) });
    let taken: Vec<String> = app.semester.iter().flat_map(|s| &s.disk).map(|e| e.name.to_lowercase()).collect();
    let names: Vec<String> = files.iter().map(|f| f.name().to_lowercase()).collect();
    let mut ready = true;
    let mut dropped = None;

    ui.add_enabled_ui(!*working, |ui| {
        if files.len() > 1 {
            let mut shared = String::new();
            ui.horizontal(|ui| {
                ui.label("Set the module for all");
                shared = module_picker(app, ui, "all");
            });
            if !shared.is_empty() {
                files.iter_mut().for_each(|f| f.prefix = shared.clone());
            }
        }
        let height = (ui.ctx().content_rect().height() - 260.0).max(160.0);
        ScrollArea::vertical().max_height(height).show(ui, |ui| {
            for (i, f) in files.iter_mut().enumerate() {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(icon(if f.source.is_dir() { Kind::Folder } else { Kind::File }));
                        ui.add(egui::Label::new(RichText::new(&f.original).weak()).truncate())
                            .on_hover_text(f.source.display().to_string());
                    });
                    ui.horizontal(|ui| {
                        let hint = "Module, or a semester (Y3S2), year (AY2627) or Degree";
                        ui.add(TextEdit::singleline(&mut f.prefix).hint_text("CS3230").desired_width(80.0))
                            .on_hover_text(hint);
                        let picked = module_picker(app, ui, &i.to_string());
                        if !picked.is_empty() {
                            f.prefix = picked;
                        }
                        ui.add_enabled(
                            !f.keep_name,
                            TextEdit::singleline(&mut f.title).hint_text("Tutorial 3 solutions").desired_width(300.0),
                        );
                        ui.checkbox(&mut f.keep_name, "Keep original name")
                            .on_hover_text("For code, datasets, and submissions whose name the module dictates");
                    });
                    let name = f.name();
                    let clash = taken.contains(&name.to_lowercase())
                        || names.iter().filter(|n| **n == name.to_lowercase()).count() > 1;
                    let problem = if clash { Some(format!("{name} already exists")) } else { naming::problem(&name) };
                    let empty = !f.keep_name && naming::pascal(&f.title).is_empty();
                    ui.horizontal_wrapped(|ui| {
                        if empty {
                            ui.label(RichText::new("Enter a title").weak());
                        } else if let Some(p) = &problem {
                            ui.colored_label(ui.visuals().error_fg_color, p);
                        } else {
                            ui.label(RichText::new(&name).strong());
                            if !f.keep_name && !naming::follows_convention(&name) {
                                ui.colored_label(warn_color(ui), "Add a module to follow your naming convention");
                            }
                        }
                    });
                    ready &= !empty && problem.is_none();
                    let tags: Vec<String> =
                        f.tags().iter().flat_map(|(k, v)| v.iter().map(move |x| format!("{k}:{x}"))).collect();
                    if !tags.is_empty() {
                        ui.label(RichText::new(tags.join("  ")).small().weak());
                    }
                    if let Some(w) = &f.warning {
                        ui.colored_label(warn_color(ui), w);
                    }
                    show_error(ui, &f.error);
                    if names.len() > 1 && ui.small_button("Leave out").clicked() {
                        dropped = Some(i);
                    }
                });
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.selectable_value(transfer, Transfer::Move, "Move").on_hover_text("The original is removed once it has arrived");
            ui.selectable_value(transfer, Transfer::Copy, "Copy").on_hover_text("The original stays where it is");
        });
    });
    if let Some(i) = dropped {
        files.remove(i);
    }
    if *working {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Adding…");
        });
        return true;
    }
    match buttons(ui, "Add", ready, false) {
        Choice::Yes => {
            files.iter_mut().for_each(|f| f.error = None);
            *working = true;
            app.add_files(files, *transfer);
            true
        }
        c => c == Choice::Wait,
    }
}

fn module_picker(app: &App, ui: &mut Ui, salt: &str) -> String {
    let mut picked = String::new();
    let known = app.known_values("module");
    ui.add_enabled_ui(!known.is_empty(), |ui| {
        egui::ComboBox::from_id_salt(("module", salt)).selected_text("").width(24.0).show_ui(ui, |ui| {
            for m in known {
                ui.selectable_value(&mut picked, m.clone(), m);
            }
        });
    });
    picked
}

fn rename(
    app: &mut App,
    ui: &mut Ui,
    id: &Id,
    text: &mut String,
    links: &Option<Vec<String>>,
    error: &mut Option<String>,
) -> Stay {
    title(ui, format!("Rename {}", id.0));
    let response = ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY));
    focus_once(ui, &response);
    let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let problem = naming::problem(text.trim());
    if let Some(p) = &problem {
        ui.colored_label(ui.visuals().error_fg_color, p);
    } else if naming::split_ext(text.trim()).1.to_lowercase() != naming::split_ext(&id.0).1.to_lowercase() {
        ui.colored_label(warn_color(ui), "This changes the file type");
    }
    match links.as_deref() {
        None => {
            ui.label(RichText::new("Checking notes for links…").weak());
        }
        Some([]) => {}
        Some(notes) => {
            ui.colored_label(
                warn_color(ui),
                format!("These notes link to it, and the links will stop working: {}", notes.join(", ")),
            );
        }
    }
    show_error(ui, error);
    match buttons(ui, "Rename", problem.is_none(), enter) {
        Choice::Yes => match app.rename(id, text) {
            Ok(()) => false,
            Err(e) => {
                *error = Some(e);
                true
            }
        },
        c => c == Choice::Wait,
    }
}

fn remove(app: &mut App, ui: &mut Ui, ids: &[Id]) -> Stay {
    let Some(s) = &app.semester else { return false };
    let exists = |i: &Id| !i.1 && s.disk.iter().any(|e| e.name == i.0);
    let (files, entries): (Vec<&Id>, Vec<&Id>) = ids.iter().partition(|i| exists(i));
    title(ui, match ids {
        [one] => format!("Remove {}?", one.0),
        many => format!("Remove {} items?", many.len()),
    });
    if !files.is_empty() {
        ui.label(format!("{} to the Recycle Bin, and the tags are removed.", if files.len() == 1 { "The file goes" } else { "The files go" }));
    }
    if entries.iter().any(|i| i.1) {
        ui.label("For a repo, only the link is removed. A clone on this computer stays.");
    }
    if entries.iter().any(|i| !i.1) {
        ui.label("For a missing file, its saved tags are removed.");
    }
    if ids.len() > 1 {
        ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
            ids.iter().for_each(|i| {
                ui.label(RichText::new(&i.0).weak());
            });
        });
    }
    match buttons(ui, "Remove", true, false) {
        Choice::Yes => {
            app.remove(ids);
            false
        }
        c => c == Choice::Wait,
    }
}

fn relink(app: &mut App, ui: &mut Ui, old: &str) -> Stay {
    title(ui, format!("Which file is {old} now?"));
    ui.label("Its tags move to the file you pick. Only files without tags are listed.");
    let mut files: Vec<String> = app
        .semester
        .iter()
        .flat_map(|s| &s.rows)
        .filter(|r| r.kind != Kind::Repo && !r.missing && r.tags.is_empty())
        .map(|r| r.name.clone())
        .collect();
    let ext = crate::query::extension(old);
    files.sort_by_key(|f| (crate::query::extension(f) != ext, f.to_lowercase()));
    let mut picked = None;
    ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
        if files.is_empty() {
            ui.label(RichText::new("Every file here already has tags").weak());
        }
        for f in &files {
            if ui.selectable_label(false, f).clicked() {
                picked = Some(f.clone());
            }
        }
    });
    if let Some(p) = picked {
        app.relink(old, &p);
        return false;
    }
    ui.add_space(8.0);
    !ui.button("Cancel").clicked()
}

// ---- Shared pieces ----

#[derive(PartialEq)]
enum Choice {
    Yes,
    No,
    Wait,
}

fn buttons(ui: &mut Ui, yes: &str, enabled: bool, enter: bool) -> Choice {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let accept = ui.add_enabled(enabled, Button::new(RichText::new(yes).strong())).clicked();
        if ui.button("Cancel").clicked() {
            Choice::No
        } else if accept || (enabled && enter) {
            Choice::Yes
        } else {
            Choice::Wait
        }
    })
    .inner
}

fn title(ui: &mut Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text).heading()).wrap());
    ui.add_space(4.0);
}

fn show_error(ui: &mut Ui, error: &Option<String>) {
    if let Some(e) = error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
}

/// Puts the cursor in a field when its dialog opens, without taking it back later.
fn focus_once(ui: &Ui, response: &egui::Response) {
    let key = response.id.with("focused");
    let frame = ui.ctx().cumulative_frame_nr();
    let last = ui.data_mut(|d| d.get_temp::<u64>(key));
    if last.is_none_or(|l| l + 1 < frame) {
        response.request_focus();
    }
    ui.data_mut(|d| d.insert_temp(key, frame));
}

/// Returns true when Enter is pressed in the field.
fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str, first: bool) -> bool {
    ui.label(label);
    let response = ui.add(TextEdit::singleline(text).hint_text(hint.to_owned()).desired_width(340.0));
    if first {
        focus_once(ui, &response);
    }
    ui.end_row();
    response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn folder(ui: &mut Ui, label: &str, path: &mut std::path::PathBuf) {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut text = path.display().to_string();
        if ui.add(TextEdit::singleline(&mut text).desired_width(260.0)).changed() {
            *path = Path::new(&text).to_owned();
        }
        if ui.button("Browse…").clicked()
            && let Some(p) = rfd::FileDialog::new().set_directory(&*path).pick_folder()
        {
            *path = p;
        }
    });
    ui.end_row();
}
