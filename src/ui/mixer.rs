//! The mixer: master and insert tracks, each with a meter, a fader, a pan knob, and
//! mute / solo.

use super::rack::{channels_on, track_label_with};
use super::widgets::{self, db_text, pan_text};
use crate::audio::MAX_TRACKS;
use crate::i18n::tr;
use crate::model::{MAX_GAIN, Project};
use crate::tf;
use crate::theme::{self, pal};
use eframe::egui::{self, CornerRadius, Margin, RichText, Ui};

pub enum MixerAction {
    Rename(usize),
}

const STRIP_W: f32 = 76.0;

pub fn show(
    ui: &mut Ui,
    project: &mut Project,
    levels: &[[f32; 2]; MAX_TRACKS + 1],
) -> Vec<MixerAction> {
    let mut actions = Vec::new();
    ui.horizontal(|ui| {
        ui.label(theme::title(tr("Mixeur", "Mixer")));
    });
    // Everything but the fader takes about 120 px of a strip: keep the strip inside the
    // panel, or the panel would grow to fit it, frame after frame.
    let fader_h = (ui.available_height() - 130.0).clamp(48.0, 220.0);
    egui::ScrollArea::horizontal()
        .id_salt("hertx-mixer")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (track, &level) in levels.iter().enumerate() {
                    strip(ui, project, track, level, fader_h, &mut actions);
                    if track == 0 {
                        ui.add_space(8.0);
                    }
                }
            });
        });
    actions
}

fn strip(
    ui: &mut Ui,
    project: &mut Project,
    track: usize,
    level: [f32; 2],
    fader_h: f32,
    actions: &mut Vec<MixerAction>,
) {
    let c = pal();
    let feeding = channels_on(project, track);
    let any_solo = project.mixer.iter().any(|t| t.solo);
    let master = track == 0;
    let title = if master {
        "Master".to_owned()
    } else {
        track_label_with(&project.mixer, track)
    };
    let silent = !master && {
        let t = &project.mixer[track - 1];
        t.mute || (any_solo && !t.solo)
    };
    egui::Frame::new()
        // A translucent fill reads on the panel in both themes (the light tile is the
        // panel's own white).
        .fill(if master { c.selected } else { c.fill })
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(STRIP_W - 16.0);
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let resp = widgets::clipped_label(
                    ui,
                    &title,
                    STRIP_W - 16.0,
                    RichText::new(&title)
                        .family(theme::medium())
                        .size(12.0)
                        .color(if silent { c.muted } else { c.text }),
                );
                let tip = if feeding.is_empty() {
                    tr("Aucun canal routé ici", "No channel routed here").to_owned()
                } else {
                    tf!("Canaux : {}", "Channels: {}", feeding.join(", "))
                };
                let resp = resp.on_hover_text(tip);
                if !master && resp.double_clicked() {
                    actions.push(MixerAction::Rename(track));
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add_space(((STRIP_W - 16.0) - 40.0) / 2.0);
                    widgets::meter(ui, level, fader_h);
                    if master {
                        widgets::fader(ui, &mut project.master_volume, MAX_GAIN, fader_h);
                    } else {
                        widgets::fader(ui, &mut project.mixer[track - 1].volume, MAX_GAIN, fader_h);
                    }
                });
                let gain = if master {
                    project.master_volume
                } else {
                    project.mixer[track - 1].volume
                };
                ui.label(
                    RichText::new(db_text(gain))
                        .size(11.0)
                        .family(egui::FontFamily::Monospace)
                        .color(c.muted),
                );
                if master {
                    // Keeps the strips aligned: the master has no pan or mute.
                    ui.add_space(24.0 + 22.0 + 6.0);
                } else {
                    let t = &mut project.mixer[track - 1];
                    widgets::knob(ui, &mut t.pan, -1.0..=1.0, 0.0, true, |v| {
                        tf!("Panoramique {}", "Pan {}", pan_text(v))
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.add_space(((STRIP_W - 16.0) - 52.0) / 2.0);
                        widgets::chip(ui, &mut t.mute, "M", c.error, tr("Couper", "Mute"));
                        widgets::chip(ui, &mut t.solo, "S", c.meter_high, tr("Solo", "Solo"));
                    });
                }
            });
        });
}
