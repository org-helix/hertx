//! The pattern tabs above the rack, and the song: the chain of patterns below it.

use super::widgets;
use crate::i18n::tr;
use crate::model::{LENGTHS, Project};
use crate::tf;
use crate::theme::{self, pal};
use eframe::egui::{self, CornerRadius, RichText, Sense, Ui, vec2};

pub enum PatternAction {
    Rename(usize),
}

/// Pattern tabs, "+", and the length of the selected pattern.
pub fn bar(ui: &mut Ui, project: &mut Project, playing: Option<usize>) -> Vec<PatternAction> {
    let c = pal();
    let mut actions = Vec::new();
    ui.horizontal(|ui| {
        ui.label(theme::title("Patterns"));
        ui.add_space(8.0);
        let count = project.patterns.len();
        for i in 0..count {
            if i >= project.patterns.len() {
                break; // one was deleted from its menu this frame
            }
            let selected = project.view.current_pattern == i;
            let name = project.patterns[i].name.clone();
            let resp = ui.add(egui::Button::selectable(selected, &name));
            if playing == Some(i) {
                let r = resp.rect;
                ui.painter().circle_filled(
                    egui::pos2(r.right() - 6.0, r.top() + 6.0),
                    3.0,
                    c.playhead,
                );
            }
            if resp.clicked() {
                project.view.current_pattern = i;
            }
            if resp.double_clicked() {
                actions.push(PatternAction::Rename(i));
            }
            resp.context_menu(|ui| {
                if ui.button(tr("Renommer…", "Rename…")).clicked() {
                    actions.push(PatternAction::Rename(i));
                }
                if ui.button(tr("Dupliquer", "Duplicate")).clicked() {
                    project.duplicate_pattern(i);
                }
                if ui
                    .button(tr("Ajouter à la song", "Add to the song"))
                    .clicked()
                {
                    project.song.push(i);
                }
                if ui.button(tr("Vider", "Clear")).clicked() {
                    project.patterns[i].steps.clear();
                }
                ui.separator();
                if ui
                    .add_enabled(count > 1, egui::Button::new(tr("Supprimer", "Delete")))
                    .clicked()
                {
                    project.remove_pattern(i);
                }
            });
        }
        if widgets_ghost(ui, "+")
            .on_hover_text(tr("Nouveau pattern", "New pattern"))
            .clicked()
        {
            project.add_pattern();
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pattern = project.current_pattern_mut();
            for &len in LENGTHS.iter().rev() {
                if ui
                    .add(egui::Button::selectable(
                        pattern.length == len,
                        len.to_string(),
                    ))
                    .clicked()
                {
                    pattern.set_length(len);
                }
            }
            ui.label(theme::eyebrow(tr("Pas", "Steps")));
        });
    });
    actions
}

fn widgets_ghost(ui: &mut Ui, text: &str) -> egui::Response {
    theme::ghost_button(ui, RichText::new(text).size(18.0))
}

/// The song: patterns in play order. Click a block to edit its pattern.
pub fn song(ui: &mut Ui, project: &mut Project, playing_pos: Option<usize>) {
    let c = pal();
    ui.horizontal(|ui| {
        ui.label(theme::title("Song"));
        let bars = project.song_steps() as f32 / 16.0;
        ui.label(theme::muted(if bars == 1.0 {
            tr("1 mesure", "1 bar").to_owned()
        } else {
            tf!("{bars} mesures", "{bars} bars")
        }));
        ui.add_space(8.0);
        let current = project.view.current_pattern;
        let name = project.patterns[current].name.clone();
        if theme::ghost_button(ui, tf!("+ {name}", "+ {name}"))
            .on_hover_text(tr(
                "Ajouter le pattern sélectionné à la fin de la song",
                "Add the selected pattern at the end of the song",
            ))
            .clicked()
        {
            project.song.push(current);
        }
        if !project.song.is_empty() && theme::ghost_button(ui, tr("Vider", "Clear")).clicked() {
            project.song.clear();
        }
    });
    egui::ScrollArea::horizontal()
        .id_salt("hertx-song")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if project.song.is_empty() {
                    ui.label(theme::muted(tr(
                        "Ajoutez des patterns pour construire le morceau, puis passez en mode Song.",
                        "Add patterns to build the track, then switch to Song mode.",
                    )));
                }
                let mut action = None;
                for (pos, &p) in project.song.iter().enumerate() {
                    let Some(pattern) = project.patterns.get(p) else {
                        continue;
                    };
                    let width = (pattern.length as f32 / 16.0) * 88.0 - 4.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
                    let selected = project.view.current_pattern == p;
                    let fill = if selected {
                        c.selected
                    } else if resp.hovered() {
                        c.fill_hover
                    } else {
                        c.tile
                    };
                    let painter = ui.painter();
                    painter.rect_filled(rect, CornerRadius::same(8), fill);
                    painter.with_clip_rect(rect.shrink(6.0)).text(
                        egui::pos2(rect.left() + 10.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &pattern.name,
                        egui::FontId::new(13.0, theme::medium()),
                        c.text,
                    );
                    if playing_pos == Some(pos) {
                        widgets::ring(ui, rect, c.playhead);
                    }
                    if resp.clicked() {
                        project.view.current_pattern = p;
                    }
                    let last = project.song.len() - 1;
                    resp.context_menu(|ui| {
                        if ui
                            .add_enabled(pos > 0, egui::Button::new(tr("← Déplacer", "← Move")))
                            .clicked()
                        {
                            action = Some(SongEdit::Swap(pos, pos - 1));
                        }
                        if ui
                            .add_enabled(
                                pos < last,
                                egui::Button::new(tr("Déplacer →", "Move →")),
                            )
                            .clicked()
                        {
                            action = Some(SongEdit::Swap(pos, pos + 1));
                        }
                        if ui.button(tr("Dupliquer", "Duplicate")).clicked() {
                            action = Some(SongEdit::Duplicate(pos));
                        }
                        ui.separator();
                        if ui.button(tr("Retirer", "Remove")).clicked() {
                            action = Some(SongEdit::Remove(pos));
                        }
                    });
                }
                match action {
                    Some(SongEdit::Swap(a, b)) => project.song.swap(a, b),
                    Some(SongEdit::Duplicate(pos)) => {
                        let p = project.song[pos];
                        project.song.insert(pos + 1, p);
                    }
                    Some(SongEdit::Remove(pos)) => {
                        project.song.remove(pos);
                    }
                    None => {}
                }
            });
        });
}

enum SongEdit {
    Swap(usize, usize),
    Duplicate(usize),
    Remove(usize),
}
