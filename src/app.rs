//! The application: holds the project, keeps the audio engine in step with it, lays out
//! the panels, and handles files, dialogs and shortcuts.

use crate::audio::commands::Command;
use crate::audio::device::Audio;
use crate::audio::engine::EngineState;
use crate::audio::sample::{EXTENSIONS, is_audio_file};
use crate::audio::{DEFAULT_RATE, MAX_TRACKS};
use crate::history::History;
use crate::i18n::{self, Lang, tr};
use crate::io;
use crate::model::{PlayMode, Project, SampleSource};
use crate::render::{self, BitDepth};
use crate::samples::SampleCache;
use crate::tf;
use crate::theme::{self, pal};
use crate::titlebar;
use crate::ui::browser::{Browser, BrowserAction};
use crate::ui::mixer::{self, MixerAction};
use crate::ui::patterns::{self, PatternAction};
use crate::ui::rack::{self, RackAction, RackState};
use crate::ui::transport::{self, Status};
use eframe::egui::{
    self, Align2, CentralPanel, CornerRadius, Frame, Id, Key, KeyboardShortcut, Margin, Modifiers,
    Panel, Rect, RichText, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

const PREFS_KEY: &str = "hertx-prefs";

/// Kept between sessions (eframe's app storage).
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    /// None until the first launch has picked one from the system.
    lang: Option<Lang>,
    dark: bool,
    folders: Vec<PathBuf>,
    last_dir: Option<PathBuf>,
    /// 16, 24 or 32 (float).
    export_bits: u16,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            lang: None,
            dark: true,
            folders: Vec::new(),
            last_dir: None,
            export_bits: 24,
        }
    }
}

enum RenameTarget {
    Channel(usize),
    Pattern(usize),
    Track(usize),
}

/// What to do once unsaved changes are dealt with.
#[derive(Clone)]
enum Pending {
    New,
    Open(Option<PathBuf>),
    Quit,
}

enum Modal {
    Rename {
        target: RenameTarget,
        text: String,
        focused: bool,
    },
    Unsaved(Pending),
    About,
}

struct Toast {
    text: String,
    error: bool,
    until: f64,
}

pub struct App {
    project: Project,
    history: History,
    /// The project as last saved or opened, to tell whether it has unsaved changes.
    saved: Project,
    path: Option<PathBuf>,
    audio: Audio,
    samples: SampleCache,
    /// The project the engine plays, as last sent.
    sent: Option<Project>,
    dark: bool,
    browser: Browser,
    rack: RackState,
    /// Meter levels on screen, falling back slowly after each peak.
    levels: [[f32; 2]; MAX_TRACKS + 1],
    last_dir: Option<PathBuf>,
    export_bits: u16,
    toast: Option<Toast>,
    modal: Option<Modal>,
    allow_close: bool,
    window_title: String,
    now: f64,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        let prefs: Prefs = cc
            .storage
            .and_then(|s| eframe::get_value(s, PREFS_KEY))
            .unwrap_or_default();
        i18n::set_lang(prefs.lang.unwrap_or_else(i18n::system_lang));
        theme::install(&cc.egui_ctx, prefs.dark);
        let project = Project::starter();
        let mut app = Self {
            history: History::new(&project),
            saved: project.clone(),
            project,
            path: None,
            audio: Audio::start(),
            samples: SampleCache::default(),
            sent: None,
            dark: prefs.dark,
            browser: Browser::new(prefs.folders),
            rack: RackState::default(),
            levels: [[0.0; 2]; MAX_TRACKS + 1],
            last_dir: prefs.last_dir,
            export_bits: prefs.export_bits,
            toast: None,
            modal: None,
            allow_close: false,
            window_title: String::new(),
            now: 0.0,
        };
        if let Some(path) = open {
            app.open_path(&path);
        }
        app
    }

    fn dirty(&self) -> bool {
        !self.saved.same_content(&self.project)
    }

    fn playing(&self) -> bool {
        self.audio.shared.playing.load(Ordering::Relaxed)
    }

    /// Project name for the title bar, and whether it has unsaved changes.
    pub fn title(&self) -> (String, bool) {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("Sans titre", "Untitled").to_owned());
        (name, self.dirty())
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            error: false,
            until: self.now + 3.0,
        });
    }

    fn toast_error(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            error: true,
            until: self.now + 6.0,
        });
    }

    // ── Audio ─────────────────────────────────────────────────────────────

    /// Sends the project to the engine when it changed since the last send.
    fn sync_engine(&mut self) {
        if !self.audio.has_output() || self.sent.as_ref() == Some(&self.project) {
            return;
        }
        let samples = &mut self.samples;
        let state = EngineState::from_project(&self.project, |s| samples.get(s));
        if self.audio.send(Command::State(state)) {
            self.sent = Some(self.project.clone());
        }
    }

    fn toggle_play(&mut self) {
        if !self.audio.has_output() {
            self.toast_error(tr(
                "Pas de sortie audio : branchez un casque ou des enceintes, puis relancez hertx.",
                "No audio output: connect headphones or speakers, then restart hertx.",
            ));
            return;
        }
        if self.playing() {
            self.audio.send(Command::Stop);
        } else {
            self.sync_engine();
            self.audio.send(Command::Play);
        }
    }

    fn stop(&mut self) {
        if self.playing() {
            self.audio.send(Command::Stop);
        }
    }

    fn update_levels(&mut self, dt: f32) {
        let fall = 10_f32.powf(-30.0 * dt / 20.0); // 30 dB per second
        for (track, sides) in self.levels.iter_mut().enumerate() {
            for (side, level) in sides.iter_mut().enumerate() {
                let peak = self.audio.shared.take_peak(track, side);
                *level = peak.max(*level * fall);
                if *level < 1e-4 {
                    *level = 0.0;
                }
            }
        }
    }

    // ── Channels ──────────────────────────────────────────────────────────

    /// Tries to load a sample, and says so when it can't.
    fn check_sample(&mut self, source: &SampleSource) {
        if self.samples.get(source).is_none() {
            let err = self.samples.error(source).unwrap_or_default().to_owned();
            self.toast_error(tf!(
                "Impossible de lire {} : {err}",
                "Can't read {}: {err}",
                source.default_name()
            ));
        }
    }

    fn add_channel(&mut self, source: SampleSource) {
        match self.project.add_channel(&source) {
            Some(index) => {
                self.rack.selected = Some(index);
                self.check_sample(&source);
            }
            None => self.toast_error(tr("Le rack est plein.", "The rack is full.")),
        }
    }

    fn set_source(&mut self, index: usize, source: SampleSource) {
        let Some(ch) = self.project.channels.get_mut(index) else {
            return;
        };
        // A name that came from the old sample follows the new one.
        let auto_named = ch.name.is_empty()
            || ch.source.as_ref().map(SampleSource::default_name) == Some(ch.name.clone());
        if auto_named {
            ch.name = source.default_name();
        }
        ch.source = Some(source.clone());
        self.check_sample(&source);
    }

    fn pick_audio_files(&mut self, many: bool) -> Vec<PathBuf> {
        let mut dialog = rfd::FileDialog::new().add_filter(tr("Audio", "Audio"), &EXTENSIONS);
        if let Some(dir) = &self.last_dir {
            dialog = dialog.set_directory(dir);
        }
        let files = if many {
            dialog.pick_files().unwrap_or_default()
        } else {
            dialog.pick_file().into_iter().collect()
        };
        if let Some(dir) = files.first().and_then(|f| f.parent()) {
            self.last_dir = Some(dir.to_path_buf());
        }
        files
    }

    fn add_files(&mut self) {
        for path in self.pick_audio_files(true) {
            self.add_channel(SampleSource::File(path));
        }
    }

    fn add_folder(&mut self, folder: PathBuf) {
        if !self.browser.folders.contains(&folder) {
            self.browser.folders.push(folder);
        }
    }

    // ── Files ─────────────────────────────────────────────────────────────

    /// Runs `pending`, first asking to save unsaved changes.
    fn request(&mut self, pending: Pending, ctx: &egui::Context) {
        if self.dirty() {
            self.modal = Some(Modal::Unsaved(pending));
        } else {
            self.perform(pending, ctx);
        }
    }

    fn perform(&mut self, pending: Pending, ctx: &egui::Context) {
        match pending {
            Pending::New => self.load_project(Project::starter(), None),
            Pending::Open(path) => {
                let path = path.or_else(|| {
                    let mut dialog = rfd::FileDialog::new().add_filter("hertx", &[io::EXTENSION]);
                    if let Some(dir) = &self.last_dir {
                        dialog = dialog.set_directory(dir);
                    }
                    dialog.pick_file()
                });
                if let Some(path) = path {
                    self.open_path(&path);
                }
            }
            Pending::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn open_path(&mut self, path: &Path) {
        match io::load(path) {
            Ok(project) => {
                self.last_dir = path.parent().map(Path::to_path_buf);
                self.load_project(project, Some(path.to_path_buf()));
                self.samples.retry_failed();
                let missing: Vec<String> = self
                    .project
                    .channels
                    .iter()
                    .filter_map(|c| c.source.clone())
                    .filter(|s| self.samples.get(s).is_none())
                    .map(|s| s.default_name())
                    .collect();
                if !missing.is_empty() {
                    self.toast_error(tf!(
                        "Samples introuvables : {}",
                        "Samples not found: {}",
                        missing.join(", ")
                    ));
                }
            }
            Err(err) => self.toast_error(tf!(
                "Impossible d’ouvrir {} : {err}",
                "Can't open {}: {err}",
                path.display()
            )),
        }
    }

    fn load_project(&mut self, project: Project, path: Option<PathBuf>) {
        self.stop();
        self.project = project;
        self.history.reset(&self.project);
        self.saved = self.project.clone();
        self.path = path;
        self.rack.selected = None;
    }

    fn save(&mut self, choose: bool) -> bool {
        let path = match (&self.path, choose) {
            (Some(path), false) => Some(path.clone()),
            _ => {
                let (name, _) = self.title();
                let mut dialog = rfd::FileDialog::new()
                    .add_filter("hertx", &[io::EXTENSION])
                    .set_file_name(format!("{name}.{}", io::EXTENSION));
                if let Some(dir) = &self.last_dir {
                    dialog = dialog.set_directory(dir);
                }
                dialog.save_file()
            }
        };
        let Some(mut path) = path else {
            return false;
        };
        if path.extension().and_then(|e| e.to_str()) != Some(io::EXTENSION) {
            path.set_extension(io::EXTENSION);
        }
        match io::save(&self.project, &path) {
            Ok(()) => {
                self.saved = self.project.clone();
                self.last_dir = path.parent().map(Path::to_path_buf);
                self.path = Some(path);
                self.toast(tr("Projet enregistré", "Project saved"));
                true
            }
            Err(err) => {
                self.toast_error(tf!("Impossible d’enregistrer : {err}", "Can't save: {err}"));
                false
            }
        }
    }

    fn export(&mut self) {
        let (name, _) = self.title();
        let mut dialog = rfd::FileDialog::new()
            .add_filter("WAV", &["wav"])
            .set_file_name(format!("{name}.wav"));
        if let Some(dir) = &self.last_dir {
            dialog = dialog.set_directory(dir);
        }
        let Some(mut path) = dialog.save_file() else {
            return;
        };
        if path.extension().and_then(|e| e.to_str()) != Some("wav") {
            path.set_extension("wav");
        }
        let samples = &mut self.samples;
        let state = EngineState::from_project(&self.project, |s| samples.get(s));
        let audio = render::render(state, DEFAULT_RATE, render::TAIL_SECS);
        let depth = match self.export_bits {
            16 => BitDepth::Int16,
            32 => BitDepth::Float32,
            _ => BitDepth::Int24,
        };
        let secs = audio.len() as f64 / 2.0 / f64::from(DEFAULT_RATE);
        match render::write_wav(&path, &audio, DEFAULT_RATE, depth) {
            Ok(()) => {
                let file = path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.toast(tf!(
                    "Exporté : {file} ({secs:.1} s)",
                    "Exported: {file} ({secs:.1} s)"
                ));
            }
            Err(err) => {
                self.toast_error(tf!("Impossible d’exporter : {err}", "Can't export: {err}"))
            }
        }
    }

    fn undo(&mut self) {
        self.history.undo(&mut self.project);
    }

    fn redo(&mut self) {
        self.history.redo(&mut self.project);
    }

    // ── Menus and shortcuts ───────────────────────────────────────────────

    pub fn menus(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let item = |ui: &mut Ui, label: &str, keys: &str| {
            ui.add(egui::Button::new(label).shortcut_text(keys))
                .clicked()
        };
        ui.menu_button(tr("Fichier", "File"), |ui| {
            if item(ui, tr("Nouveau projet", "New project"), "Ctrl+N") {
                self.request(Pending::New, &ctx);
            }
            if item(ui, tr("Ouvrir…", "Open…"), "Ctrl+O") {
                self.request(Pending::Open(None), &ctx);
            }
            ui.separator();
            if item(ui, tr("Enregistrer", "Save"), "Ctrl+S") {
                self.save(false);
            }
            if item(ui, tr("Enregistrer sous…", "Save as…"), "Ctrl+Maj+S") {
                self.save(true);
            }
            ui.separator();
            if item(ui, tr("Exporter en WAV…", "Export as WAV…"), "Ctrl+E") {
                self.export();
            }
            ui.menu_button(tr("Format d’export", "Export format"), |ui| {
                for (bits, label) in [
                    (16, tr("WAV 16 bits", "WAV 16-bit")),
                    (24, tr("WAV 24 bits", "WAV 24-bit")),
                    (32, tr("WAV 32 bits flottant", "WAV 32-bit float")),
                ] {
                    if ui.radio(self.export_bits == bits, label).clicked() {
                        self.export_bits = bits;
                    }
                }
            });
            ui.separator();
            if ui.button(tr("Quitter", "Quit")).clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        });
        ui.menu_button(tr("Édition", "Edit"), |ui| {
            if ui
                .add_enabled(
                    self.history.can_undo(),
                    egui::Button::new(tr("Annuler", "Undo")).shortcut_text("Ctrl+Z"),
                )
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled(
                    self.history.can_redo(),
                    egui::Button::new(tr("Rétablir", "Redo")).shortcut_text("Ctrl+Y"),
                )
                .clicked()
            {
                self.redo();
            }
            ui.separator();
            if ui.button(tr("Nouveau pattern", "New pattern")).clicked() {
                self.project.add_pattern();
            }
            if ui
                .button(tr("Ajouter des samples…", "Add samples…"))
                .clicked()
            {
                self.add_files();
            }
            if ui
                .button(tr(
                    "Ajouter un dossier au navigateur…",
                    "Add a folder to the browser…",
                ))
                .clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                self.add_folder(folder);
            }
        });
        ui.menu_button(tr("Affichage", "View"), |ui| {
            let mut dark = self.dark;
            if ui
                .checkbox(&mut dark, tr("Thème sombre", "Dark theme"))
                .changed()
            {
                self.dark = dark;
                theme::apply(&ctx, dark);
            }
            ui.menu_button(tr("Langue", "Language"), |ui| {
                for lang in Lang::ALL {
                    if ui.radio(i18n::lang() == lang, lang.native_name()).clicked() {
                        i18n::set_lang(lang);
                    }
                }
            });
        });
        ui.menu_button(tr("Aide", "Help"), |ui| {
            if ui
                .button(tr("Raccourcis et à propos", "Shortcuts and about"))
                .clicked()
            {
                self.modal = Some(Modal::About);
            }
        });
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.modal.is_some() {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let sc = KeyboardShortcut::new;
        // Shift variants first: Ctrl+S also matches Ctrl+Shift+S.
        let (redo, undo, save_as, save, open, new, export, play) = ctx.input_mut(|i| {
            (
                i.consume_shortcut(&sc(cmd_shift, Key::Z)) || i.consume_shortcut(&sc(cmd, Key::Y)),
                i.consume_shortcut(&sc(cmd, Key::Z)),
                i.consume_shortcut(&sc(cmd_shift, Key::S)),
                i.consume_shortcut(&sc(cmd, Key::S)),
                i.consume_shortcut(&sc(cmd, Key::O)),
                i.consume_shortcut(&sc(cmd, Key::N)),
                i.consume_shortcut(&sc(cmd, Key::E)),
                !typing && i.consume_key(Modifiers::NONE, Key::Space),
            )
        });
        if redo && !typing {
            self.redo();
        }
        if undo && !typing {
            self.undo();
        }
        if save_as {
            self.save(true);
        } else if save {
            self.save(false);
        }
        if open {
            self.request(Pending::Open(None), ctx);
        }
        if new {
            self.request(Pending::New, ctx);
        }
        if export {
            self.export();
        }
        if play {
            self.toggle_play();
        }
    }

    // ── Window events ─────────────────────────────────────────────────────

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty() && !self.allow_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.modal = Some(Modal::Unsaved(Pending::Quit));
        }
    }

    /// Files dropped on the window: a project opens, samples become channels, folders
    /// go to the browser.
    fn dropped_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        for path in files {
            if path.extension().and_then(|e| e.to_str()) == Some(io::EXTENSION) {
                self.request(Pending::Open(Some(path)), ctx);
                return;
            } else if path.is_dir() {
                self.add_folder(path);
            } else if is_audio_file(&path) {
                self.add_channel(SampleSource::File(path));
            }
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let (name, dirty) = self.title();
        let title = format!("{}{name} — hertx", if dirty { "• " } else { "" });
        if title != self.window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    // ── Actions from the panels ───────────────────────────────────────────

    fn rack_action(&mut self, action: RackAction) {
        match action {
            RackAction::Audition(i) => {
                self.sync_engine();
                self.audio.send(Command::Audition(i));
            }
            RackAction::Rename(i) => {
                if let Some(ch) = self.project.channels.get(i) {
                    self.modal = Some(Modal::Rename {
                        target: RenameTarget::Channel(i),
                        text: ch.name.clone(),
                        focused: false,
                    });
                }
            }
            RackAction::ChooseFile(i) => {
                if let Some(path) = self.pick_audio_files(false).pop() {
                    self.set_source(i, SampleSource::File(path));
                }
            }
            RackAction::SetSource(i, source) => self.set_source(i, source),
            RackAction::Duplicate(i) => {
                if let Some(new) = self.project.duplicate_channel(i) {
                    self.rack.selected = Some(new);
                }
            }
            RackAction::Remove(i) => {
                self.project.remove_channel(i);
                self.rack.selected = None;
            }
            RackAction::Move(from, to) => {
                self.project.move_channel(from, to);
                self.rack.selected = Some(to);
            }
            RackAction::AddChannel(source) => self.add_channel(source),
            RackAction::AddFromFile => self.add_files(),
        }
    }

    fn browser_action(&mut self, action: BrowserAction) {
        match action {
            BrowserAction::Preview(source) => match self.samples.preview(&source) {
                Ok(sample) => {
                    if !self.audio.send(Command::Preview(sample)) && !self.audio.has_output() {
                        self.toast_error(tr("Pas de sortie audio", "No audio output"));
                    }
                }
                Err(err) => self.toast_error(tf!(
                    "Impossible de lire {} : {err}",
                    "Can't read {}: {err}",
                    source.default_name()
                )),
            },
            BrowserAction::Add(source) => self.add_channel(source),
            BrowserAction::AddFolder => {
                let mut dialog = rfd::FileDialog::new();
                if let Some(dir) = &self.last_dir {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(folder) = dialog.pick_folder() {
                    self.add_folder(folder);
                }
            }
            BrowserAction::RemoveFolder(i) => {
                if i < self.browser.folders.len() {
                    self.browser.folders.remove(i);
                }
            }
        }
    }

    // ── Overlays ──────────────────────────────────────────────────────────

    fn show_modal(&mut self, ctx: &egui::Context) {
        let Some(modal) = &mut self.modal else {
            return;
        };
        let mut close = false;
        match modal {
            Modal::Rename {
                target,
                text,
                focused,
            } => {
                let mut apply = false;
                let resp = egui::Modal::new(Id::unique("hertx-rename")).show(ctx, |ui| {
                    ui.set_width(320.0);
                    ui.label(theme::title(tr("Renommer", "Rename")));
                    ui.add_space(8.0);
                    let edit =
                        ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    if !*focused {
                        edit.request_focus();
                        *focused = true;
                    }
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        apply = true;
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, "OK").clicked() {
                            apply = true;
                        }
                        if theme::ghost_button(ui, tr("Annuler", "Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                if resp.should_close() {
                    close = true;
                }
                if apply {
                    let name = text.trim().to_owned();
                    if !name.is_empty() {
                        match target {
                            RenameTarget::Channel(i) => {
                                if let Some(ch) = self.project.channels.get_mut(*i) {
                                    ch.name = name;
                                }
                            }
                            RenameTarget::Pattern(i) => {
                                if let Some(p) = self.project.patterns.get_mut(*i) {
                                    p.name = name;
                                }
                            }
                            RenameTarget::Track(t) => {
                                if let Some(tr) = self.project.mixer.get_mut(*t - 1) {
                                    tr.name = name;
                                }
                            }
                        }
                    }
                    close = true;
                }
            }
            Modal::Unsaved(pending) => {
                let pending = pending.clone();
                let mut choice = None;
                let resp = egui::Modal::new(Id::unique("hertx-unsaved")).show(ctx, |ui| {
                    ui.set_max_width(380.0);
                    ui.label(theme::title(tr(
                        "Enregistrer les modifications ?",
                        "Save changes?",
                    )));
                    ui.add_space(4.0);
                    ui.label(theme::muted(tr(
                        "Le projet contient des modifications non enregistrées. Elles seront \
                         perdues si vous ne les enregistrez pas.",
                        "The project has unsaved changes. They will be lost if you don't save \
                         them.",
                    )));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, tr("Enregistrer", "Save")).clicked() {
                            choice = Some(true);
                        }
                        if ui
                            .add(
                                egui::Button::new(tr("Ne pas enregistrer", "Don't save"))
                                    .min_size(vec2(0.0, 32.0)),
                            )
                            .clicked()
                        {
                            choice = Some(false);
                        }
                        if theme::ghost_button(ui, tr("Annuler", "Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                if resp.should_close() {
                    close = true;
                }
                match choice {
                    Some(true) => {
                        self.modal = None;
                        if self.save(false) {
                            self.perform(pending, ctx);
                        }
                        return;
                    }
                    Some(false) => {
                        self.modal = None;
                        self.perform(pending, ctx);
                        return;
                    }
                    None => {}
                }
            }
            Modal::About => {
                let resp = egui::Modal::new(Id::unique("hertx-about")).show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(theme::title(format!("hertx {}", env!("CARGO_PKG_VERSION"))));
                    ui.label(theme::muted(tr(
                        "Studio libre pour faire des beats. Logiciel libre (GPL v3), par Helix.",
                        "Free studio for making beats. Free software (GPL v3), by Helix.",
                    )));
                    ui.add_space(12.0);
                    ui.label(theme::eyebrow(tr("Raccourcis", "Shortcuts")));
                    egui::Grid::new("hertx-keys").num_columns(2).show(ui, |ui| {
                        for (keys, what) in [
                            ("Espace", tr("Lecture / arrêt", "Play / stop")),
                            ("Ctrl+Z / Ctrl+Y", tr("Annuler / rétablir", "Undo / redo")),
                            ("Ctrl+S", tr("Enregistrer", "Save")),
                            ("Ctrl+O", tr("Ouvrir", "Open")),
                            ("Ctrl+E", tr("Exporter en WAV", "Export as WAV")),
                            (
                                tr("Clic / glisser", "Click / drag"),
                                tr("Activer des pas", "Turn steps on"),
                            ),
                            (
                                tr("Clic droit", "Right-click"),
                                tr("Effacer des pas", "Erase steps"),
                            ),
                            ("Ctrl + molette", tr("Vélocité d’un pas", "Step velocity")),
                            (
                                tr("Double-clic", "Double-click"),
                                tr("Remettre un potard à zéro", "Reset a knob"),
                            ),
                        ] {
                            ui.label(RichText::new(keys).family(egui::FontFamily::Monospace));
                            ui.label(what);
                            ui.end_row();
                        }
                    });
                    ui.add_space(12.0);
                    if theme::primary_button(ui, "OK").clicked() {
                        close = true;
                    }
                });
                if resp.should_close() {
                    close = true;
                }
            }
        }
        if close {
            self.modal = None;
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else { return };
        if self.now > toast.until {
            self.toast = None;
            return;
        }
        let c = pal();
        let (fill, color) = if toast.error {
            (c.error, c.on_status)
        } else {
            (c.inverse, c.on_inverse)
        };
        egui::Area::new(Id::unique("hertx-toast"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(fill)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(520.0);
                        ui.label(RichText::new(&toast.text).color(color));
                    });
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }

    /// The name of the sample being dragged, under the pointer.
    fn show_drag(&self, ctx: &egui::Context) {
        let Some(source) = egui::DragAndDrop::payload::<SampleSource>(ctx) else {
            return;
        };
        let Some(pos) = ctx.pointer_latest_pos() else {
            return;
        };
        let c = pal();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::unique("hertx-drag"),
        ));
        let galley = painter.layout_no_wrap(
            source.default_name(),
            egui::FontId::new(13.0, theme::medium()),
            c.on_inverse,
        );
        let rect = Rect::from_min_size(pos + vec2(14.0, 10.0), galley.size() + vec2(20.0, 10.0));
        painter.rect_filled(rect, CornerRadius::same(8), c.inverse);
        painter.galley(rect.min + vec2(10.0, 5.0), galley, c.on_inverse);
    }
}

impl eframe::App for App {
    /// Opaque, in the theme's colour: hairlines drawn between panels blend into it.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        pal().panel.to_normalized_gamma_f32()
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let prefs = Prefs {
            lang: Some(i18n::lang()),
            dark: self.dark,
            folders: self.browser.folders.clone(),
            last_dir: self.last_dir.clone(),
            export_bits: self.export_bits,
        };
        eframe::set_value(storage, PREFS_KEY, &prefs);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.now = ctx.input(|i| i.time);
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        self.handle_close(&ctx);
        self.dropped_files(&ctx);
        self.shortcuts(&ctx);
        self.audio.collect_garbage();
        self.update_levels(dt);
        self.update_title(&ctx);

        let playing = self.playing();
        let position = self.audio.shared.position();
        let c = pal();
        let window = ui.max_rect();

        Panel::top("hertx-titlebar")
            .exact_size(titlebar::HEIGHT)
            .frame(Frame::new().fill(c.panel))
            .show(ui, |ui| titlebar::show(self, ui));

        let toggle = Panel::top("hertx-transport")
            .exact_size(52.0)
            .frame(
                Frame::new()
                    .fill(c.panel)
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ui, |ui| {
                transport::show(
                    ui,
                    &mut self.project,
                    Status {
                        playing,
                        position,
                        audio_error: self.audio.error.as_deref(),
                        rate: self.audio.rate,
                    },
                )
            })
            .inner;

        let browser_actions = Panel::left("hertx-browser")
            .resizable(true)
            .default_size(230.0)
            .min_size(170.0)
            .max_size(460.0)
            .frame(Frame::new().fill(c.panel).inner_margin(Margin::same(12)))
            .show(ui, |ui| self.browser.show(ui))
            .inner;

        let mixer_actions = Panel::bottom("hertx-mixer")
            .resizable(true)
            .default_size(270.0)
            .min_size(190.0)
            .max_size((window.height() - 280.0).max(200.0))
            .frame(Frame::new().fill(c.panel).inner_margin(Margin::same(12)))
            .show(ui, |ui| mixer::show(ui, &mut self.project, &self.levels))
            .inner;

        let pattern_playing = playing.then_some(position.pattern);
        let playhead = (playing && position.pattern == self.project.view.current_pattern)
            .then_some(position.step);
        let song_pos = if playing && self.project.view.mode == PlayMode::Song {
            position.song_pos
        } else {
            None
        };
        let (pattern_actions, rack_actions) = CentralPanel::default()
            .frame(Frame::new().fill(c.canvas).inner_margin(Margin::same(16)))
            .show(ui, |ui| {
                let pattern_actions = patterns::bar(ui, &mut self.project, pattern_playing);
                ui.add_space(4.0);
                let full = ui.available_rect_before_wrap();
                let song_h = 78.0;
                let rack_bottom = (full.bottom() - song_h - 12.0).max(full.top() + 60.0);
                let rack_rect = Rect::from_min_max(full.min, pos2(full.right(), rack_bottom));
                let rack_actions = ui
                    .scope_builder(UiBuilder::new().max_rect(rack_rect), |ui| {
                        egui::ScrollArea::both()
                            .id_salt("hertx-rack")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                rack::show(
                                    ui,
                                    &mut self.project,
                                    &self.samples,
                                    &mut self.rack,
                                    playhead,
                                )
                            })
                            .inner
                    })
                    .inner;
                let song_rect =
                    Rect::from_min_max(pos2(full.left(), full.bottom() - song_h), full.max);
                ui.scope_builder(UiBuilder::new().max_rect(song_rect), |ui| {
                    patterns::song(ui, &mut self.project, song_pos);
                });
                (pattern_actions, rack_actions)
            })
            .inner;

        titlebar::resize_edges(ui, window);

        if toggle {
            self.toggle_play();
        }
        for action in rack_actions {
            self.rack_action(action);
        }
        for action in browser_actions {
            self.browser_action(action);
        }
        for PatternAction::Rename(i) in pattern_actions {
            self.modal = Some(Modal::Rename {
                target: RenameTarget::Pattern(i),
                text: self.project.patterns[i].name.clone(),
                focused: false,
            });
        }
        for MixerAction::Rename(t) in mixer_actions {
            self.modal = Some(Modal::Rename {
                target: RenameTarget::Track(t),
                text: self.project.mixer[t - 1].name.clone(),
                focused: false,
            });
        }

        self.show_modal(&ctx);
        self.show_toast(&ctx);
        self.show_drag(&ctx);

        let settled = !ctx.input(|i| i.pointer.any_down());
        self.history.track(&self.project, settled);
        self.sync_engine();
        if playing || self.levels.iter().flatten().any(|&l| l > 0.0) {
            ctx.request_repaint();
        }
    }
}
