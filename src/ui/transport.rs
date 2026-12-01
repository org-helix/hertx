//! The transport bar: play / stop, pattern or song mode, tempo, swing, master volume,
//! position.

use super::widgets::{self, db_text};
use crate::audio::sequencer::Position;
use crate::i18n::tr;
use crate::model::{BPM_RANGE, MAX_GAIN, PlayMode, Project};
use crate::tf;
use crate::theme::{self, pal};
use eframe::egui::{self, CornerRadius, Rect, RichText, Sense, Shape, Ui, pos2, vec2};

pub struct Status<'a> {
    pub playing: bool,
    pub position: Position,
    pub audio_error: Option<&'a str>,
    pub rate: u32,
}

/// Returns true when play / stop was clicked.
pub fn show(ui: &mut Ui, project: &mut Project, status: Status) -> bool {
    let c = pal();
    let mut toggle = false;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if play_button(ui, status.playing)
            .on_hover_text(if status.playing {
                tr("Arrêter (Espace)", "Stop (Space)")
            } else {
                tr("Lecture (Espace)", "Play (Space)")
            })
            .clicked()
        {
            toggle = true;
        }

        ui.add_space(4.0);
        for (mode, label, tip) in [
            (
                PlayMode::Pattern,
                "Pattern",
                tr(
                    "Boucler le pattern sélectionné",
                    "Loop the selected pattern",
                ),
            ),
            (
                PlayMode::Song,
                "Song",
                tr("Jouer la song, puis boucler", "Play the song, then loop"),
            ),
        ] {
            if ui
                .add(egui::Button::selectable(project.view.mode == mode, label))
                .on_hover_text(tip)
                .clicked()
            {
                project.view.mode = mode;
            }
        }

        ui.separator();
        ui.label(theme::eyebrow("Tempo"));
        ui.add(
            egui::DragValue::new(&mut project.bpm)
                .range(BPM_RANGE)
                .speed(0.25)
                .min_decimals(0)
                .max_decimals(2)
                .suffix(" BPM"),
        )
        .on_hover_text(tr(
            "Glisser pour régler, double-clic pour saisir",
            "Drag to change, double-click to type",
        ));

        ui.label(theme::eyebrow("Swing"));
        ui.add(
            egui::Slider::new(&mut project.swing, 0.0..=1.0)
                .show_value(true)
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
                .custom_parser(|s| {
                    s.trim()
                        .trim_end_matches('%')
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .map(|v| v / 100.0)
                }),
        )
        .on_hover_text(tr(
            "Retarde les doubles croches paires",
            "Pushes the off-beat sixteenths late",
        ));

        ui.separator();
        ui.label(theme::eyebrow("Master"));
        widgets::knob(
            ui,
            &mut project.master_volume,
            0.0..=MAX_GAIN,
            0.9,
            false,
            |v| tf!("Volume master {}", "Master volume {}", db_text(v)),
        );

        ui.separator();
        ui.label(
            RichText::new(position_text(project, &status))
                .family(egui::FontFamily::Monospace)
                .size(15.0)
                .color(if status.playing { c.text } else { c.muted }),
        )
        .on_hover_text(tr("Mesure . temps . pas", "Bar . beat . step"));

        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| match status.audio_error {
                Some(err) => {
                    ui.label(
                        RichText::new(tr("Pas de sortie audio", "No audio output")).color(c.error),
                    )
                    .on_hover_text(err);
                }
                None => {
                    ui.label(theme::muted(format!(
                        "{} kHz",
                        f64::from(status.rate) / 1000.0
                    )))
                    .on_hover_text(tr("Fréquence de la sortie audio", "Audio output rate"));
                }
            },
        );
    });
    toggle
}

/// "bar.beat.step" from the start of the song (song mode) or of the pattern.
fn position_text(project: &Project, status: &Status) -> String {
    if !status.playing {
        return "1.1.1".to_owned();
    }
    let p = status.position;
    let before: usize = match p.song_pos {
        Some(pos) => project
            .song
            .iter()
            .take(pos)
            .filter_map(|&i| project.patterns.get(i))
            .map(|pat| pat.length)
            .sum(),
        None => 0,
    };
    let step = before + p.step;
    format!("{}.{}.{}", step / 16 + 1, (step % 16) / 4 + 1, step % 4 + 1)
}

/// Red square button with a play triangle or a stop square, drawn (no font glyph).
fn play_button(ui: &mut Ui, playing: bool) -> egui::Response {
    let c = pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 34.0), Sense::click());
    let fill = if resp.hovered() {
        c.accent_hover
    } else {
        c.accent
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let m = rect.center();
    if playing {
        p.rect_filled(
            Rect::from_center_size(m, vec2(11.0, 11.0)),
            CornerRadius::same(2),
            c.on_accent,
        );
    } else {
        p.add(Shape::convex_polygon(
            vec![
                pos2(m.x - 5.0, m.y - 7.0),
                pos2(m.x + 8.0, m.y),
                pos2(m.x - 5.0, m.y + 7.0),
            ],
            c.on_accent,
            egui::Stroke::NONE,
        ));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}
