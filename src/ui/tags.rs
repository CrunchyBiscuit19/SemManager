//! The tag editor on the right. It edits every selected item at once.

use eframe::egui::{self, Button, Key, RichText, Ui};

use super::{icon, table, warn_color};
use crate::app::App;
use crate::clock;
use crate::model::{self, AXES, Axis, missing_required};
use crate::naming;
use crate::scan::Row;

/// How many of the selected items hold a value.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    None,
    Some,
    All,
}

pub fn draw(app: &mut App, ui: &mut Ui) {
    let rows: Vec<Row> = app.selected_rows().into_iter().cloned().collect();
    if rows.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            ui.label("Select files to see and edit their tags");
        });
        return;
    }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.add_space(4.0);
        if let [one] = &rows[..] {
            details(app, ui, one);
        } else {
            ui.heading(format!("{} items", rows.len()));
            ui.label(RichText::new("Changes apply to all of them. Tags ending in … are on only some.").weak());
        }
        let blocked = app.semester.as_ref().is_some_and(|s| s.error.is_some());
        ui.add_enabled_ui(!blocked, |ui| {
            suggestions(app, ui, &rows);
            ui.separator();
            for a in AXES {
                axis(app, ui, a, &rows);
            }
        });
    });
}

fn details(app: &mut App, ui: &mut Ui, r: &Row) {
    ui.add(egui::Label::new(RichText::new(format!("{} {}", icon(r.kind), r.name)).strong()).wrap());
    let mut facts = Vec::new();
    if let Some(u) = &r.url {
        facts.push(u.clone());
        facts.extend(app.repo_status.get(u).map(|s| s.text()));
    }
    facts.extend(r.size.map(size));
    facts.extend(r.modified.map(clock::display));
    if !facts.is_empty() {
        ui.label(RichText::new(facts.join("   ")).weak().small());
    }
    if r.missing {
        ui.colored_label(
            warn_color(ui),
            "Not in the folder right now. It may still be syncing, or it was renamed or deleted. Its tags are kept.",
        );
    }
    if r.is_repo_folder {
        ui.colored_label(warn_color(ui), "This is a git repo. Keep it as a link and work on it outside Google Drive.");
    }
    ui.horizontal_wrapped(|ui| table::actions(app, ui, r));
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.0} KB", bytes as f64 / 1e3),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

fn suggestions(app: &mut App, ui: &mut Ui, rows: &[Row]) {
    // Only for categories that are still empty, so nothing chosen by hand is second-guessed.
    let new_for = |name: &str, held: &model::Tags| -> Vec<(String, String)> {
        naming::suggest(name)
            .into_iter()
            .filter(|(k, _)| held.get(k).is_none_or(|v| v.is_empty()))
            .flat_map(|(k, v)| v.into_iter().map(move |x| (k.clone(), x)))
            .collect()
    };
    let mut all: Vec<String> =
        rows.iter().flat_map(|r| new_for(&r.name, &r.tags)).map(|(k, v)| format!("{k}:{v}")).collect();
    all.sort();
    all.dedup();
    if all.is_empty() {
        return;
    }
    ui.add_space(4.0);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(if rows.len() == 1 { "Suggested from the name" } else { "Suggested from each name" }).strong());
        ui.label(all.join("  "));
        if ui.button("Use these").clicked() {
            app.edit_selected(|name, tags| {
                for (k, v) in new_for(name, tags) {
                    model::add(tags, &k, &v);
                }
            });
        }
    });
}

fn axis(app: &mut App, ui: &mut Ui, a: &'static Axis, rows: &[Row]) {
    let needed = rows.iter().any(|r| missing_required(&r.tags).contains(&a.key));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(a.label).strong());
        if needed {
            ui.label(RichText::new("needed").small().color(warn_color(ui)));
        }
    });
    let held = |value: &str| match rows.iter().filter(|r| model::has(&r.tags, a.key, value)).count() {
        0 => Held::None,
        n if n == rows.len() => Held::All,
        _ => Held::Some,
    };

    let mut toggled: Option<(String, Held)> = None;
    let empty = !a.is_fixed() && rows.iter().all(|r| r.tags.get(a.key).is_none_or(|v| v.is_empty()));
    let chips = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (value, hint) in a.values {
            let h = held(value);
            if chip(ui, value, h).on_hover_text(*hint).clicked() {
                toggled = Some(((*value).to_owned(), h));
            }
        }
        // Free text, and values from a newer version that this one does not know.
        let known = |v: &str| a.values.iter().any(|(x, _)| *x == v);
        let mut others: Vec<&String> =
            rows.iter().filter_map(|r| r.tags.get(a.key)).flatten().filter(|v| !known(v)).collect();
        others.sort();
        others.dedup();
        for v in others {
            let h = held(v);
            let hint = if h == Held::Some { "Add to all" } else { "Remove" };
            let text = if h == Held::All { format!("{v}  ✖") } else { v.clone() };
            if chip(ui, &text, h).on_hover_text(hint).clicked() {
                toggled = Some((v.clone(), h));
            }
        }
    };
    if !empty {
        ui.horizontal_wrapped(chips);
    }

    if !a.is_fixed() {
        input(app, ui, a, &mut toggled);
    }

    if let Some((value, h)) = toggled {
        if h == Held::All {
            app.edit_selected(|_, t| model::remove(t, a.key, &value));
        } else {
            app.edit_selected(|_, t| model::add(t, a.key, &value));
        }
    }
}

fn chip(ui: &mut Ui, text: &str, held: Held) -> egui::Response {
    let mut label = RichText::new(if held == Held::Some { format!("{text} …") } else { text.to_owned() });
    if held == Held::Some {
        label = label.italics();
    }
    ui.add(Button::new(label).selected(held == Held::All).wrap_mode(egui::TextWrapMode::Extend))
}

fn input(app: &mut App, ui: &mut Ui, a: &'static Axis, picked: &mut Option<(String, Held)>) {
    let known = app.known_values(a.key);
    let text = app.inputs.entry(a.key).or_default();
    let mut submit = false;
    let response = ui.horizontal(|ui| {
        let edit = egui::TextEdit::singleline(text).hint_text(a.hint).desired_width(ui.available_width() - 60.0);
        let response = ui.add(edit);
        submit = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        submit |= ui.add_enabled(!text.trim().is_empty(), Button::new("Add")).clicked();
        response
    });
    // Values already in use, so the same thing isn't spelled two ways.
    let typed = text.trim().to_lowercase();
    if response.inner.has_focus() || !typed.is_empty() {
        let near: Vec<&String> = known
            .iter()
            .filter(|v| v.to_lowercase().contains(&typed) && !(v.to_lowercase() == typed))
            .take(6)
            .collect();
        if !near.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for v in near {
                    if ui.small_button(v).clicked() {
                        *picked = Some((v.clone(), Held::None));
                    }
                }
            });
        }
    }
    if submit && !typed.is_empty() {
        let value = match a.key {
            "module" | "session" => text.trim().to_uppercase(),
            _ => text.trim().to_owned(),
        };
        let value = known.into_iter().find(|v| v.to_lowercase() == value.to_lowercase()).unwrap_or(value);
        *picked = Some((value, Held::None));
        response.inner.request_focus();
    }
    if picked.is_some() {
        text.clear();
    }
}
