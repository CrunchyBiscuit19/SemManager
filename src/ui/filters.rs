//! Checkboxes on the left. Each one adds or removes a term in the query bar.

use std::collections::BTreeMap;

use eframe::egui::{self, Checkbox, RichText, Ui};

use crate::app::App;
use crate::model::{AXES, Kind};
use crate::query::{self, Tick};

pub fn draw(app: &mut App, ui: &mut Ui) {
    // Free text is filed under its lower-case form, because filters ignore capitals.
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut types: BTreeMap<String, usize> = BTreeMap::new();
    let mut spelling: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut count = |key: &str, value: &str| {
        let k = (key.to_owned(), value.to_lowercase());
        *counts.entry(k.clone()).or_default() += 1;
        spelling.entry(k).or_insert_with(|| value.to_owned());
    };
    for r in app.semester.iter().flat_map(|s| &s.rows) {
        r.tags.iter().for_each(|(key, values)| values.iter().for_each(|v| count(key, v)));
        r.states.iter().for_each(|s| count("is", s));
        count("kind", r.kind.key());
        if r.kind == Kind::File {
            *types.entry(query::extension(&r.name)).or_default() += 1;
        }
    }
    let n = |key: &str, value: &str| counts.get(&(key.to_owned(), value.to_lowercase())).copied().unwrap_or(0);

    ui.add_enabled_ui(app.query_error.is_none(), |ui| {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            section(ui, "Needs attention", true, |ui| {
                for (state, hint) in query::STATES {
                    row(app, ui, "is", state, state, hint, n("is", state));
                }
            });
            for a in AXES {
                let open = matches!(a.key, "module" | "activity" | "role");
                section(ui, a.label, open, |ui| {
                    if a.is_fixed() {
                        for (value, hint) in a.values {
                            row(app, ui, a.key, value, value, hint, n(a.key, value));
                        }
                    } else {
                        let used: Vec<_> = spelling.iter().filter(|((k, _), _)| k == a.key).collect();
                        if used.is_empty() {
                            ui.label(RichText::new("None yet").weak());
                        }
                        for (_, value) in used {
                            row(app, ui, a.key, value, value, "", n(a.key, value));
                        }
                    }
                    row(app, ui, a.key, query::NONE, "not set", "Items without this tag", missing(app, a.key));
                });
            }
            section(ui, "Kind", false, |ui| {
                for k in Kind::ALL {
                    row(app, ui, "kind", k.key(), k.key(), "", n("kind", k.key()));
                }
            });
            section(ui, "File type", false, |ui| {
                for (t, count) in types.iter().filter(|(t, _)| !t.is_empty()) {
                    row(app, ui, "type", t, t, "", *count);
                }
            });
        });
    });
}

fn missing(app: &App, key: &str) -> usize {
    app.semester.iter().flat_map(|s| &s.rows).filter(|r| r.tags.get(key).is_none_or(|v| v.is_empty())).count()
}

fn section(ui: &mut Ui, title: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(title).strong()).default_open(open).show(ui, add);
}

fn row(app: &mut App, ui: &mut Ui, key: &str, value: &str, label: &str, hint: &str, count: usize) {
    let tick = query::tick(&app.query, key, value);
    let mut on = tick == Tick::On;
    let mut text = RichText::new(format!("{label}  {count}"));
    if count == 0 && tick == Tick::Off {
        text = text.weak();
    }
    let response = ui.add(Checkbox::new(&mut on, text).indeterminate(tick == Tick::Partial));
    let clicked = response.clicked();
    if tick == Tick::Partial {
        response.on_hover_text("Used inside brackets or after \"not\". Edit it in the query bar");
    } else if !hint.is_empty() {
        response.on_hover_text(hint);
    }
    if clicked && tick != Tick::Partial {
        app.toggle_filter(key, value, on);
    }
}
