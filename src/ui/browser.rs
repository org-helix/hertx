//! The browser: the built-in kit and the user's sample folders.
//! Click to hear a sound, double-click or drag it onto the rack to use it.

use crate::audio::drumsynth::Drum;
use crate::audio::sample::is_audio_file;
use crate::i18n::tr;
use crate::model::SampleSource;
use crate::theme::{self, pal};
use eframe::egui::{self, Align2, CornerRadius, FontId, Response, Sense, Ui, pos2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub enum BrowserAction {
    Preview(SampleSource),
    Add(SampleSource),
    AddFolder,
    RemoveFolder(usize),
}

#[derive(Default)]
pub struct Browser {
    pub folders: Vec<PathBuf>,
    /// Folder contents, read once (Refresh reads them again).
    listings: HashMap<PathBuf, Vec<(PathBuf, bool)>>,
    selected: Option<SampleSource>,
}

impl Browser {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self {
            folders,
            ..Default::default()
        }
    }

    pub fn show(&mut self, ui: &mut Ui) -> Vec<BrowserAction> {
        let mut actions = Vec::new();
        ui.label(theme::title(tr("Navigateur", "Browser")));
        ui.label(theme::muted(tr(
            "Clic : écouter · double-clic ou glisser : ajouter",
            "Click: listen · double-click or drag: add",
        )));
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("hertx-browser")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::CollapsingHeader::new(tr("Kit Helix", "Helix kit"))
                    .id_salt("hertx-kit")
                    .default_open(true)
                    .show(ui, |ui| {
                        for drum in Drum::ALL {
                            let source = SampleSource::Builtin(drum);
                            self.item(ui, drum.name(), source, &mut actions);
                        }
                    });
                for i in 0..self.folders.len() {
                    let folder = self.folders[i].clone();
                    let name = folder
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| folder.display().to_string());
                    let header = egui::CollapsingHeader::new(name)
                        .id_salt(("hertx-folder", &folder))
                        .default_open(true)
                        .show(ui, |ui| self.dir(ui, &folder, &mut actions));
                    header
                        .header_response
                        .on_hover_text(folder.display().to_string())
                        .context_menu(|ui| {
                            if ui.button(tr("Actualiser", "Refresh")).clicked() {
                                self.listings.clear();
                            }
                            if ui
                                .button(tr("Retirer du navigateur", "Remove from the browser"))
                                .clicked()
                            {
                                actions.push(BrowserAction::RemoveFolder(i));
                            }
                        });
                }
                ui.add_space(8.0);
                if theme::ghost_button(ui, tr("+ Ajouter un dossier…", "+ Add a folder…")).clicked()
                {
                    actions.push(BrowserAction::AddFolder);
                }
            });
        actions
    }

    fn dir(&mut self, ui: &mut Ui, dir: &Path, actions: &mut Vec<BrowserAction>) {
        let entries = self
            .listings
            .entry(dir.to_path_buf())
            .or_insert_with(|| list(dir))
            .clone();
        if entries.is_empty() {
            ui.label(theme::muted(tr("Aucun fichier audio", "No audio file")));
        }
        for (path, is_dir) in entries {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if is_dir {
                egui::CollapsingHeader::new(name)
                    .id_salt(("hertx-folder", &path))
                    .default_open(false)
                    .show(ui, |ui| self.dir(ui, &path, actions));
            } else {
                self.item(ui, &name, SampleSource::File(path), actions);
            }
        }
    }

    fn item(
        &mut self,
        ui: &mut Ui,
        label: &str,
        source: SampleSource,
        actions: &mut Vec<BrowserAction>,
    ) {
        let selected = self.selected.as_ref() == Some(&source);
        let resp = row(ui, label, selected);
        if resp.clicked() {
            self.selected = Some(source.clone());
            actions.push(BrowserAction::Preview(source.clone()));
        }
        if resp.double_clicked() {
            actions.push(BrowserAction::Add(source.clone()));
        }
        if let SampleSource::File(path) = &source {
            resp.clone().on_hover_text(path.display().to_string());
        }
        resp.dnd_set_drag_payload(source);
    }
}

fn row(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let c = pal();
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click_and_drag());
    let fill = if selected {
        Some(c.selected)
    } else if resp.hovered() {
        Some(c.fill_hover)
    } else {
        None
    };
    let p = ui.painter();
    if let Some(fill) = fill {
        p.rect_filled(rect, CornerRadius::same(6), fill);
    }
    p.with_clip_rect(rect.shrink2(vec2(8.0, 0.0))).text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(13.0, egui::FontFamily::Proportional),
        c.body,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    resp
}

/// Sub-folders and audio files of `dir`, folders first, in name order. Hidden entries
/// are skipped.
fn list(dir: &Path) -> Vec<(PathBuf, bool)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<(PathBuf, bool)> = read
        .filter_map(Result::ok)
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| {
            let path = e.path();
            let is_dir = e.file_type().ok()?.is_dir();
            (is_dir || is_audio_file(&path)).then_some((path, is_dir))
        })
        .collect();
    entries.sort_by_key(|(p, is_dir)| {
        (
            !is_dir,
            p.file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
        )
    });
    entries
}
