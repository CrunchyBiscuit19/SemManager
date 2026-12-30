//! Draws the window. All changes go through `App`.

mod dialogs;
mod filters;
mod table;
mod tags;

use eframe::egui::{self, Align, Color32, Key, Layout, Modifiers, RichText, Ui};

use crate::app::{App, Dialog, Id};
use crate::model::Kind;
use crate::query::{self, Mode};
use crate::settings::folder_name;

pub fn draw(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    egui::Panel::top("top").show(ui, |ui| {
        ui.add_space(4.0);
        toolbar(app, ui);
        ui.add_space(4.0);
    });
    egui::Panel::bottom("status").show(ui, |ui| status_bar(app, ui));

    if app.semester.is_none() {
        egui::CentralPanel::default().show(ui, |ui| welcome(app, ui));
    } else {
        banners(app, ui);
        egui::Panel::left("filters")
            .resizable(true)
            .default_size(200.0)
            .min_size(170.0)
            .show(ui, |ui| filters::draw(app, ui));
        egui::Panel::right("tags")
            .resizable(true)
            .default_size(320.0)
            .min_size(260.0)
            .show(ui, |ui| tags::draw(app, ui));
        egui::CentralPanel::default().show(ui, |ui| {
            query_bar(app, ui);
            ui.add_space(4.0);
            table::draw(app, ui);
        });
    }

    dialogs::draw(app, &ctx);
    if app.dialog.is_none() {
        shortcuts(app, &ctx);
    }
    drag_and_drop(app, &ctx);
}

pub fn warn_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(240, 180, 90) } else { Color32::from_rgb(160, 90, 0) }
}

pub fn icon(kind: Kind) -> &'static str {
    match kind {
        Kind::File => "📄",
        Kind::Folder => "📁",
        Kind::Repo => "🔗",
    }
}

fn toolbar(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        let current = app.semester.as_ref().map(|s| s.name());
        ui.menu_button(format!("{}  ▼", current.as_deref().unwrap_or("Choose a semester")), |ui| {
            for dir in app.semesters.clone() {
                let open = app.semester.as_ref().is_some_and(|s| s.store.dir == dir);
                if ui.selectable_label(open, folder_name(&dir)).clicked() {
                    ui.close();
                    app.open_semester(&dir);
                }
            }
            if !app.semesters.is_empty() {
                ui.separator();
            }
            if ui.button("Open another folder…").clicked() {
                ui.close();
                pick_semester(app);
            }
        });

        ui.add_enabled_ui(app.semester.is_some(), |ui| {
            if ui.button("Open in Obsidian").on_hover_text("Opens this semester as its own vault").clicked() {
                app.open_in_obsidian(None);
            }
            ui.menu_button("Add  ▼", |ui| {
                if ui.button("Files…").clicked() {
                    ui.close();
                    let picked = rfd::FileDialog::new().set_title("Add files").pick_files();
                    app.dropped(picked.unwrap_or_default());
                }
                if ui.button("Folder as one item…").clicked() {
                    ui.close();
                    let picked = rfd::FileDialog::new().set_title("Add a folder").pick_folder();
                    app.dropped(picked.into_iter().collect());
                }
                if ui.button("New git repo…").on_hover_text("Creates it on GitHub and clones it").clicked() {
                    ui.close();
                    app.show(Dialog::NewRepo {
                        name: String::new(),
                        module: String::new(),
                        private: true,
                        working: false,
                        error: None,
                    });
                }
                if ui.button("Git repo link…").clicked() {
                    ui.close();
                    app.show(Dialog::AddRepo {
                        url: String::new(),
                        name: String::new(),
                        module: String::new(),
                        note: None,
                        error: None,
                    });
                }
            })
            .response
            .on_hover_text("You can also drag files into the window");
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Settings").clicked() {
                app.show(Dialog::Settings(app.settings.clone()));
            }
            if app.semester.is_some() && ui.button("Show folder").clicked() {
                let dir = app.semester.as_ref().map(|s| s.store.dir.clone()).unwrap_or_default();
                if let Err(e) = opener::open(&dir) {
                    app.fail(format!("The folder could not be opened: {e}"));
                }
            }
        });
    });
}

fn pick_semester(app: &mut App) {
    let picked = rfd::FileDialog::new()
        .set_title("Choose a semester folder")
        .set_directory(&app.settings.nus_dir)
        .pick_folder();
    if let Some(dir) = picked {
        app.choose_semester(&dir);
    }
}

fn welcome(app: &mut App, ui: &mut Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.3);
        ui.heading("Choose a semester folder");
        ui.label("Its files stay where they are. Tags are saved in one file inside the folder.");
        ui.add_space(12.0);
        for dir in app.semesters.clone() {
            if ui.button(folder_name(&dir)).clicked() {
                app.open_semester(&dir);
            }
        }
        if ui.button("Open a folder…").clicked() {
            pick_semester(app);
        }
    });
}

fn banners(app: &mut App, ui: &mut Ui) {
    let Some(s) = &app.semester else { return };
    if let Some(e) = &s.error {
        let (text, can_restore) = (e.to_string(), s.store.backup().is_some());
        let restorable = !matches!(e, crate::store::StoreError::Newer(_) | crate::store::StoreError::Io(_));
        egui::Panel::top("error").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().error_fg_color, text);
                ui.label("Tags can't be changed until this is fixed.");
                if restorable && can_restore && ui.button("Restore from backup").clicked() {
                    app.recover();
                }
            });
        });
    } else if s.conflicts > 0 {
        egui::Panel::top("conflict").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(warn_color(ui), "Two computers changed the tags at the same time.");
                ui.label("For each file, the newest edit is kept.");
                if ui.button("Merge").clicked() {
                    app.merge();
                }
            });
        });
    }
}

fn query_bar(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label("Match");
        for (mode, text, hint) in [
            (Mode::And, "AND", "Show files that match every part"),
            (Mode::Or, "OR", "Show files that match any part"),
        ] {
            if ui.selectable_label(app.switch == mode, text).on_hover_text(hint).clicked() && app.query_error.is_none() {
                app.flip_switch(mode);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add_enabled(!app.query_text.is_empty(), egui::Button::new("Clear")).clicked() {
                app.clear_query();
            }
            let edit = egui::TextEdit::singleline(&mut app.query_text)
                .id(egui::Id::unique("query"))
                .hint_text("Search names, or type e.g. module:CS3230 and (role:question or role:solution)")
                .desired_width(f32::INFINITY);
            if ui.add(edit).changed() {
                app.query_typed();
            }
        });
    });
    if let Some(e) = &app.query_error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    } else if let Some(h) = query::hint(&app.query) {
        ui.colored_label(warn_color(ui), h);
    }
}

fn status_bar(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if let Some(s) = &app.semester {
            let shown = app.visible().len();
            let selected = app.selected.len();
            let mut text = format!("{shown} of {} items", s.rows.len());
            if selected > 0 {
                text += &format!(", {selected} selected");
            }
            ui.label(RichText::new(text).weak());
        }
        for b in &app.busy {
            ui.separator();
            ui.spinner();
            ui.label(b);
        }
        let mut dismissed = false;
        if let Some((text, is_error)) = &app.message {
            ui.separator();
            let color = if *is_error { ui.visuals().error_fg_color } else { ui.visuals().text_color() };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                dismissed = ui.small_button("✖").on_hover_text("Dismiss").clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(text).color(color)).truncate()).on_hover_text(text);
                });
            });
        }
        if dismissed {
            app.message = None;
        }
    });
}

fn shortcuts(app: &mut App, ctx: &egui::Context) {
    let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
    if pressed(Modifiers::COMMAND, Key::F) {
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("query")));
    }
    if ctx.egui_wants_keyboard_input() || app.semester.is_none() {
        return;
    }
    if pressed(Modifiers::COMMAND, Key::A) {
        app.selected = app.visible().into_iter().map(crate::app::id).collect();
    }
    if pressed(Modifiers::NONE, Key::Escape) {
        app.selected.clear();
    }
    for (key, step) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1)] {
        if pressed(Modifiers::NONE, key) {
            move_selection(app, step);
        }
    }
    let selected: Vec<Id> = app.selected.iter().cloned().collect();
    if let [one] = &selected[..] {
        if pressed(Modifiers::NONE, Key::Enter) {
            app.open_item(one);
        }
        if pressed(Modifiers::NONE, Key::F2) {
            table::rename_or_relink(app, one);
        }
    }
    if !selected.is_empty() && pressed(Modifiers::NONE, Key::Delete) {
        app.show(Dialog::Remove { ids: selected });
    }
}

fn move_selection(app: &mut App, step: isize) {
    let ids: Vec<Id> = app.visible().into_iter().map(crate::app::id).collect();
    if ids.is_empty() {
        return;
    }
    let at = app.anchor.as_ref().and_then(|a| ids.iter().position(|i| i == a));
    let next = match at {
        Some(i) => i.saturating_add_signed(step).min(ids.len() - 1),
        None => 0,
    };
    app.selected = [ids[next].clone()].into();
    app.anchor = Some(ids[next].clone());
    app.scroll_to = app.anchor.clone();
}

fn drag_and_drop(app: &mut App, ctx: &egui::Context) {
    let dropped: Vec<_> =
        ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
    if !dropped.is_empty() {
        app.dropped(dropped);
    }
    let hovering = ctx.input(|i| i.raw.hovered_files.len());
    if hovering > 0 {
        let rect = ctx.content_rect();
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop"));
        let painter = ctx.layer_painter(layer);
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(160));
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            if hovering == 1 { "Drop to add it".to_owned() } else { format!("Drop to add {hovering} items") },
            egui::FontId::proportional(26.0),
            Color32::WHITE,
        );
    }
}

/// Segoe UI looks at home on Windows. The built-in font stays as the fallback.
pub fn style(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let fonts = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts/segoeui.ttf"));
    if let Some(bytes) = fonts.and_then(|p| std::fs::read(p).ok()) {
        ctx.add_font(FontInsert::new(
            "Segoe UI",
            egui::FontData::from_owned(bytes),
            vec![InsertFontFamily { family: egui::FontFamily::Proportional, priority: FontPriority::Highest }],
        ));
    }
    ctx.all_styles_mut(|s| {
        for (style, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 19.0),
        ] {
            s.text_styles.insert(style, egui::FontId::proportional(size));
        }
        s.spacing.item_spacing = egui::vec2(8.0, 5.0);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
    });
}
