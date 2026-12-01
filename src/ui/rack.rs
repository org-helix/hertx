//! The channel rack: one row per sound, with its controls and the steps of the selected
//! pattern.
//!
//! Steps: click to toggle, drag to paint across steps and rows, right-click (or drag)
//! to erase, Ctrl + wheel on a lit step to change its velocity.

use super::widgets::{self, db_text, pan_text, pitch_text};
use crate::audio::MAX_TRACKS;
use crate::audio::drumsynth::Drum;
use crate::i18n::tr;
use crate::model::{MAX_GAIN, PITCH_RANGE, Project, SampleSource};
use crate::samples::SampleCache;
use crate::tf;
use crate::theme::{self, pal};
use eframe::egui::{
    self, Align2, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

pub enum RackAction {
    Audition(usize),
    Rename(usize),
    /// Replace the channel's sample by a file chosen in a dialog.
    ChooseFile(usize),
    SetSource(usize, SampleSource),
    Duplicate(usize),
    Remove(usize),
    Move(usize, usize),
    AddChannel(SampleSource),
    AddFromFile,
}

#[derive(Default)]
pub struct RackState {
    /// While a mouse button is held after pressing on a step: the value painted on
    /// every step the pointer crosses (0 erases).
    paint: Option<f32>,
    pub selected: Option<usize>,
}

const NAME_W: f32 = 136.0;
const STEP_W: f32 = 22.0;
const STEP_H: f32 = 28.0;
const STEP_GAP: f32 = 3.0;
const GROUP_GAP: f32 = 7.0;
const DEFAULT_VELOCITY: f32 = 1.0;

fn step_x(i: usize) -> f32 {
    i as f32 * (STEP_W + STEP_GAP) + (i / 4) as f32 * GROUP_GAP
}

fn steps_width(len: usize) -> f32 {
    step_x(len.max(1) - 1) + STEP_W
}

fn source_text(source: &Option<SampleSource>, cache: &SampleCache) -> String {
    match source {
        None => tr("Aucun sample", "No sample").to_owned(),
        Some(SampleSource::Builtin(d)) => tf!("Kit Helix · {}", "Helix kit · {}", d.name()),
        Some(src @ SampleSource::File(path)) => match cache.error(src) {
            Some(err) => tf!(
                "Illisible : {}\n{err}",
                "Can't read: {}\n{err}",
                path.display()
            ),
            None => path.display().to_string(),
        },
    }
}

pub fn show(
    ui: &mut Ui,
    project: &mut Project,
    cache: &SampleCache,
    state: &mut RackState,
    playhead: Option<usize>,
) -> Vec<RackAction> {
    let c = pal();
    let mut actions = Vec::new();
    let (pointer, pressed_primary, pressed_secondary, down, zoom, ctrl) = ui.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_pressed(),
            i.pointer.secondary_pressed(),
            i.pointer.any_down(),
            i.zoom_delta(),
            i.modifiers.command,
        )
    });
    if !down {
        state.paint = None;
    }

    let pi = project.view.current_pattern.min(project.patterns.len() - 1);
    let len = project.patterns[pi].length;
    let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    let mut steps_left = None;
    let count = project.channels.len();

    for (index, ch) in project.channels.iter_mut().enumerate() {
        let pattern = &mut project.patterns[pi];
        let mixer = &project.mixer;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut active = !ch.mute;
            if widgets::led(
                ui,
                &mut active,
                tr("Activer / couper le canal", "Mute / unmute"),
            )
            .changed()
            {
                ch.mute = !active;
            }

            // Name: click to hear it, right-click for the menu, drop a sample on it.
            let (rect, resp) = ui.allocate_exact_size(vec2(NAME_W, STEP_H), Sense::click());
            let missing = matches!(&ch.source, Some(src) if cache.error(src).is_some())
                || ch.source.is_none();
            let dropping = resp.dnd_hover_payload::<SampleSource>().is_some();
            let fill = if state.selected == Some(index) {
                c.selected
            } else if resp.hovered() {
                c.fill_hover
            } else {
                c.fill
            };
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(8), fill);
            p.with_clip_rect(rect.shrink2(vec2(10.0, 0.0))).text(
                pos2(rect.left() + 10.0, rect.center().y),
                Align2::LEFT_CENTER,
                &ch.name,
                FontId::new(13.0, theme::medium()),
                if missing { c.error } else { c.text },
            );
            if dropping {
                widgets::ring(ui, rect, c.ring);
            }
            if let Some(src) = resp.dnd_release_payload::<SampleSource>() {
                actions.push(RackAction::SetSource(index, (*src).clone()));
            }
            if resp.clicked() {
                state.selected = Some(index);
                actions.push(RackAction::Audition(index));
            }
            let resp = resp.on_hover_text(source_text(&ch.source, cache));
            resp.context_menu(|ui| {
                state.selected = Some(index);
                if ui.button(tr("Renommer…", "Rename…")).clicked() {
                    actions.push(RackAction::Rename(index));
                }
                if ui
                    .button(tr("Charger un fichier…", "Load a file…"))
                    .clicked()
                {
                    actions.push(RackAction::ChooseFile(index));
                }
                ui.menu_button(tr("Kit Helix", "Helix kit"), |ui| {
                    for drum in Drum::ALL {
                        if ui.button(drum.name()).clicked() {
                            actions.push(RackAction::SetSource(index, SampleSource::Builtin(drum)));
                        }
                    }
                });
                ui.separator();
                if ui
                    .add_enabled(index > 0, egui::Button::new(tr("Monter", "Move up")))
                    .clicked()
                {
                    actions.push(RackAction::Move(index, index - 1));
                }
                if ui
                    .add_enabled(
                        index + 1 < count,
                        egui::Button::new(tr("Descendre", "Move down")),
                    )
                    .clicked()
                {
                    actions.push(RackAction::Move(index, index + 1));
                }
                if ui.button(tr("Dupliquer", "Duplicate")).clicked() {
                    actions.push(RackAction::Duplicate(index));
                }
                ui.separator();
                if ui.button(tr("Supprimer", "Delete")).clicked() {
                    actions.push(RackAction::Remove(index));
                }
            });

            widgets::knob(ui, &mut ch.volume, 0.0..=MAX_GAIN, 0.8, false, |v| {
                tf!("Volume {}", "Volume {}", db_text(v))
            });
            widgets::knob(ui, &mut ch.pan, -1.0..=1.0, 0.0, true, |v| {
                tf!("Panoramique {}", "Pan {}", pan_text(v))
            });
            widgets::knob(ui, &mut ch.pitch, PITCH_RANGE, 0.0, true, pitch_text);

            egui::ComboBox::from_id_salt(("hertx-track", ch.id))
                .width(64.0)
                .selected_text(if ch.track == 0 {
                    "M".to_owned()
                } else {
                    ch.track.to_string()
                })
                .show_ui(ui, |ui| {
                    for t in 0..=MAX_TRACKS {
                        ui.selectable_value(&mut ch.track, t, track_label_with(mixer, t));
                    }
                })
                .response
                .on_hover_text(tf!(
                    "Piste du mixeur : {}",
                    "Mixer track: {}",
                    track_label_with(mixer, ch.track)
                ));

            ui.add_space(4.0);
            let (rect, resp) =
                ui.allocate_exact_size(vec2(steps_width(len), STEP_H), Sense::click_and_drag());
            steps_left.get_or_insert(rect.left());
            let step_rect = |i: usize| {
                Rect::from_min_size(
                    pos2(rect.left() + step_x(i), rect.top()),
                    vec2(STEP_W, STEP_H),
                )
            };
            let hovered = pointer
                .filter(|_| ui.rect_contains_pointer(rect))
                .and_then(|pos| {
                    (0..len).find(|&i| step_rect(i).expand2(vec2(STEP_GAP, 0.0)).contains(pos))
                });

            if let Some(i) = hovered {
                let current = pattern.step(ch.id, i);
                if pressed_primary {
                    state.paint = Some(if current > 0.0 { 0.0 } else { DEFAULT_VELOCITY });
                }
                if pressed_secondary {
                    state.paint = Some(0.0);
                }
                if let Some(v) = state.paint.filter(|_| down)
                    && (v == 0.0 || current == 0.0)
                {
                    pattern.set_step(ch.id, i, v);
                }
                if ctrl && zoom != 1.0 && current > 0.0 {
                    pattern.set_step(ch.id, i, (current * zoom).clamp(0.05, 1.0));
                }
            }

            let p = ui.painter();
            for i in 0..len {
                let r = step_rect(i);
                let off = if (i / 4) % 2 == 0 {
                    c.step_off
                } else {
                    c.step_off_alt
                };
                p.rect_filled(r, CornerRadius::same(5), off);
                let v = pattern.step(ch.id, i);
                if v > 0.0 {
                    let h = STEP_H * (0.35 + 0.65 * v);
                    let lit = Rect::from_min_max(pos2(r.left(), r.bottom() - h), r.max);
                    let color = if ch.mute {
                        c.step_on.gamma_multiply(0.45)
                    } else {
                        c.step_on
                    };
                    p.rect_filled(lit, CornerRadius::same(5), color);
                }
                if playhead == Some(i) {
                    p.rect_stroke(
                        r,
                        CornerRadius::same(6),
                        Stroke::new(2.0, c.playhead),
                        StrokeKind::Outside,
                    );
                } else if hovered == Some(i) {
                    p.rect_stroke(
                        r,
                        CornerRadius::same(6),
                        Stroke::new(1.5, c.ring),
                        StrokeKind::Outside,
                    );
                }
            }
            if let Some(i) = hovered {
                let v = pattern.step(ch.id, i);
                if v > 0.0 && state.paint.is_none() {
                    resp.on_hover_text_at_pointer(tf!(
                        "Vélocité {:.0} % · Ctrl + molette pour la régler",
                        "Velocity {:.0} % · Ctrl + wheel to change it",
                        v * 100.0
                    ));
                }
            }
        });
    }

    // Beat numbers and the play position above the steps.
    if let Some(left) = steps_left {
        let p = ui.painter();
        for beat in 0..len / 4 {
            p.text(
                pos2(left + step_x(beat * 4) + 2.0, header.center().y),
                Align2::LEFT_CENTER,
                (beat + 1).to_string(),
                FontId::new(11.0, theme::medium()),
                c.muted,
            );
        }
        if let Some(i) = playhead {
            p.circle_filled(
                pos2(left + step_x(i) + STEP_W / 2.0, header.center().y),
                3.0,
                c.playhead,
            );
        }
    }

    if project.channels.is_empty() {
        ui.add_space(8.0);
        ui.label(theme::muted(tr(
            "Le rack est vide. Ajoutez un son du kit, ou glissez un sample depuis le navigateur.",
            "The rack is empty. Add a sound from the kit, or drag a sample from the browser.",
        )));
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_enabled_ui(project.can_add_channel(), |ui| {
            ui.menu_button(tr("+ Canal", "+ Channel"), |ui| {
                for drum in Drum::ALL {
                    if ui.button(drum.name()).clicked() {
                        actions.push(RackAction::AddChannel(SampleSource::Builtin(drum)));
                    }
                }
                ui.separator();
                if ui.button(tr("Fichier…", "File…")).clicked() {
                    actions.push(RackAction::AddFromFile);
                }
            });
        });
    });

    // Drop zone: a sample dropped below the channels becomes a new channel.
    let dragging = egui::DragAndDrop::has_payload_of_type::<SampleSource>(ui.ctx());
    let (zone, resp) =
        ui.allocate_exact_size(vec2(ui.available_width().max(200.0), 48.0), Sense::hover());
    if dragging {
        let over = resp.dnd_hover_payload::<SampleSource>().is_some();
        let p = ui.painter();
        p.rect_filled(
            zone,
            CornerRadius::same(12),
            if over { c.selected } else { c.faint },
        );
        p.text(
            zone.center(),
            Align2::CENTER_CENTER,
            tr(
                "Déposer ici pour ajouter un canal",
                "Drop here to add a channel",
            ),
            FontId::new(13.0, theme::medium()),
            c.muted,
        );
    }
    if let Some(src) = resp.dnd_release_payload::<SampleSource>() {
        actions.push(RackAction::AddChannel((*src).clone()));
    }
    actions
}

/// "Master", "3 · Snare" or "Track 3".
pub fn track_label_with(mixer: &[crate::model::MixerTrack], track: usize) -> String {
    if track == 0 {
        "Master".to_owned()
    } else {
        let name = &mixer[track - 1].name;
        if name.is_empty() {
            tf!("Piste {track}", "Track {track}")
        } else {
            format!("{track} · {name}")
        }
    }
}

/// Names of the channels that feed a mixer track.
pub fn channels_on(project: &Project, track: usize) -> Vec<String> {
    project
        .channels
        .iter()
        .filter(|c| c.track == track)
        .map(|c| c.name.clone())
        .collect()
}
