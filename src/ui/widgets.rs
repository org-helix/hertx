//! Controls a studio needs and egui doesn't have: knob, fader, level meter, LED.

use crate::i18n::tr;
use crate::theme::{self, pal};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, RichText, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use std::f32::consts::PI;
use std::ops::RangeInclusive;

/// Linear gain as decibels.
pub fn db_text(gain: f32) -> String {
    if gain < 1e-4 {
        "−∞ dB".to_owned()
    } else {
        let db = 20.0 * gain.log10();
        let db = if db.abs() < 0.05 { 0.0 } else { db };
        format!("{db:+.1} dB").replace('-', "−")
    }
}

pub fn pan_text(pan: f32) -> String {
    let pct = (pan.abs() * 100.0).round();
    if pct < 1.0 {
        tr("Centre", "Centre").to_owned()
    } else if pan < 0.0 {
        format!("{pct} % {}", tr("G", "L"))
    } else {
        format!("{pct} % {}", tr("D", "R"))
    }
}

pub fn pitch_text(semitones: f32) -> String {
    let st = semitones.round();
    if st == 0.0 {
        tr("Hauteur d’origine", "Original pitch").to_owned()
    } else {
        format!("{st:+} {}", tr("demi-tons", "semitones")).replace('-', "−")
    }
}

/// Angles of a knob's sweep: 270°, from bottom-left to bottom-right, clockwise.
const START: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

fn arc_points(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = ((to - from).abs() / 0.12).ceil().max(1.0) as usize;
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            center + radius * vec2(a.cos(), a.sin())
        })
        .collect()
}

/// A rotary knob. Drag up or down (Shift for fine steps), double-click to reset.
/// `bipolar` knobs (pan, pitch) light up from the centre.
pub fn knob(
    ui: &mut Ui,
    value: &mut f32,
    range: RangeInclusive<f32>,
    default: f32,
    bipolar: bool,
    tip: impl Fn(f32) -> String,
) -> Response {
    let c = pal();
    let size = 24.0;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    if resp.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let speed = if fine { 0.0015 } else { 0.007 };
        let delta = -resp.drag_delta().y * speed * (hi - lo);
        *value = (*value + delta).clamp(lo, hi);
        resp.mark_changed();
    }
    if resp.double_clicked() {
        *value = default;
        resp.mark_changed();
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }

    let t = ((*value - lo) / (hi - lo)).clamp(0.0, 1.0);
    let center = rect.center();
    let radius = size / 2.0 - 3.0;
    let p = ui.painter();
    let hot = resp.hovered() || resp.dragged();
    p.circle_filled(center, size / 2.0, if hot { c.fill_hover } else { c.fill });
    p.add(Shape::line(
        arc_points(center, radius, START, START + SWEEP),
        Stroke::new(2.5, c.hairline),
    ));
    let origin: f32 = if bipolar { 0.5 } else { 0.0 };
    let (a, b) = (START + SWEEP * origin.min(t), START + SWEEP * origin.max(t));
    if b - a > 0.01 {
        p.add(Shape::line(
            arc_points(center, radius, a, b),
            Stroke::new(2.5, c.accent),
        ));
    }
    let angle = START + SWEEP * t;
    p.line_segment(
        [
            center + (radius - 6.0) * vec2(angle.cos(), angle.sin()) * 0.2,
            center + (radius - 2.0) * vec2(angle.cos(), angle.sin()),
        ],
        Stroke::new(2.0, c.text),
    );
    let text = tip(*value);
    if resp.dragged() {
        resp.show_tooltip_text(text);
        resp
    } else {
        resp.on_hover_text(text)
    }
}

/// Fader position (0..=1) of a gain, on a square-law curve: finer near unity, where
/// mixing happens.
fn fader_pos(gain: f32, max: f32) -> f32 {
    (gain / max).clamp(0.0, 1.0).sqrt()
}

fn fader_gain(pos: f32, max: f32) -> f32 {
    max * pos.clamp(0.0, 1.0).powi(2)
}

/// A vertical volume fader. Drag (Shift for fine steps), double-click for 0 dB.
pub fn fader(ui: &mut Ui, gain: &mut f32, max: f32, height: f32) -> Response {
    let c = pal();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(22.0, height), Sense::click_and_drag());
    let travel = height - 12.0;
    if resp.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = -resp.drag_delta().y / travel * if fine { 0.2 } else { 1.0 };
        let pos = fader_pos(*gain, max) + delta;
        *gain = fader_gain(pos, max);
        resp.mark_changed();
    }
    if resp.double_clicked() {
        *gain = 1.0;
        resp.mark_changed();
    }
    let p = ui.painter();
    let x = rect.center().x;
    let track = Rect::from_center_size(rect.center(), vec2(4.0, travel));
    p.rect_filled(track, CornerRadius::same(2), c.fill_active);
    // 0 dB tick
    let unity = track.bottom() - travel * fader_pos(1.0, max);
    p.line_segment(
        [pos2(x - 9.0, unity), pos2(x - 4.0, unity)],
        Stroke::new(1.0, c.muted),
    );
    let y = track.bottom() - travel * fader_pos(*gain, max);
    let fill = Rect::from_min_max(pos2(track.left(), y), track.max);
    p.rect_filled(fill, CornerRadius::same(2), c.accent);
    let hot = resp.hovered() || resp.dragged();
    let handle = Rect::from_center_size(pos2(x, y), vec2(20.0, 10.0));
    p.rect_filled(
        handle,
        CornerRadius::same(3),
        if hot { c.text } else { c.body },
    );
    p.line_segment(
        [pos2(handle.left() + 4.0, y), pos2(handle.right() - 4.0, y)],
        Stroke::new(1.0, c.panel),
    );
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    resp.on_hover_text(db_text(*gain))
}

/// Level meter for two sides, -60 dB to +6 dB.
pub fn meter(ui: &mut Ui, levels: [f32; 2], height: f32) {
    let c = pal();
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, height), Sense::hover());
    let to_t = |level: f32| {
        if level <= 1e-6 {
            0.0
        } else {
            ((20.0 * level.log10() + 60.0) / 66.0).clamp(0.0, 1.0)
        }
    };
    let t_hot = to_t(0.5); // -6 dB
    let t_clip = to_t(1.0); // 0 dB
    let p = ui.painter();
    for (side, level) in levels.into_iter().enumerate() {
        let x0 = rect.left() + side as f32 * 7.0;
        let bar = Rect::from_min_max(pos2(x0, rect.top()), pos2(x0 + 5.0, rect.bottom()));
        p.rect_filled(bar, CornerRadius::same(1), c.field);
        let t = to_t(level);
        for (from, to, color) in [
            (0.0, t_hot, c.meter_low),
            (t_hot, t_clip, c.meter_high),
            (t_clip, 1.0, c.meter_clip),
        ] {
            let top = t.min(to);
            if top > from {
                let y0 = bar.bottom() - bar.height() * from;
                let y1 = bar.bottom() - bar.height() * top;
                p.rect_filled(
                    Rect::from_min_max(pos2(bar.left(), y1), pos2(bar.right(), y0)),
                    CornerRadius::ZERO,
                    color,
                );
            }
        }
    }
}

/// Round on/off light (a channel's "playing" LED). Click toggles.
pub fn led(ui: &mut Ui, on: &mut bool, tip: &str) -> Response {
    let c = pal();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(16.0, 28.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let p = ui.painter();
    let center = rect.center();
    if *on {
        p.circle_filled(center, 5.0, c.meter_low);
    } else {
        p.circle_stroke(center, 4.5, Stroke::new(1.5, c.muted));
    }
    if resp.hovered() {
        p.circle_stroke(center, 7.5, Stroke::new(1.0, c.hairline));
    }
    resp.on_hover_text(tip)
}

/// Small square toggle with a letter (mixer mute / solo).
pub fn chip(ui: &mut Ui, on: &mut bool, letter: &str, on_fill: Color32, tip: &str) -> Response {
    let c = pal();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let (fill, text) = if *on {
        (on_fill, c.on_status)
    } else if resp.hovered() {
        (c.fill_hover, c.text)
    } else {
        (c.fill, c.muted)
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(6), fill);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::new(12.0, theme::semibold()),
        text,
    );
    resp.on_hover_text(tip)
}

/// Draws a focus/hover ring around a rect.
pub fn ring(ui: &Ui, rect: Rect, color: Color32) {
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(2.0, color),
        StrokeKind::Outside,
    );
}

/// Single-line label clipped to `width`, with the full text as tooltip when cut.
pub fn clipped_label(ui: &mut Ui, text: &str, width: f32, rich: RichText) -> Response {
    ui.add_sized(
        vec2(width, 18.0),
        egui::Label::new(rich).truncate().selectable(false),
    )
    .on_hover_text(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_levels() {
        assert_eq!(db_text(1.0), "+0.0 dB");
        assert_eq!(db_text(0.5), "−6.0 dB");
        assert_eq!(db_text(0.0), "−∞ dB");
    }

    #[test]
    fn fader_curve_round_trips() {
        for g in [0.0, 0.1, 0.5, 1.0, 1.25] {
            assert!((fader_gain(fader_pos(g, 1.25), 1.25) - g).abs() < 1e-6);
        }
    }
}
