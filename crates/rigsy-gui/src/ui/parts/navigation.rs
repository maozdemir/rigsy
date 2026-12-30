use eframe::egui;
use egui::{pos2, vec2, Align2, FontId, Id, Key, Modifiers, Rect, Sense, Ui};

use super::{focus, state, State};
use crate::ui::{icons::Icon, palette::Palette, typography as ty};

#[derive(Default)]
pub struct NavMotion {
    move_to: Option<Move>,
}

struct Move {
    from: f32,
    to: f32,
    start: f64,
}

impl NavMotion {
    const SECONDS: f64 = 0.150;

    fn current(movement: &Move, now: f64) -> f32 {
        let t = ((now - movement.start) / Self::SECONDS).clamp(0.0, 1.0) as f32;
        egui::lerp(movement.from..=movement.to, t)
    }

    pub fn position(&mut self, target: f32, now: f64, reduced_motion: bool) -> f32 {
        let Some(movement) = &mut self.move_to else {
            self.move_to = Some(Move {
                from: target,
                to: target,
                start: now,
            });
            return target;
        };
        if reduced_motion {
            *movement = Move {
                from: target,
                to: target,
                start: now,
            };
        } else if movement.to != target {
            *movement = Move {
                from: Self::current(movement, now),
                to: target,
                start: now,
            };
        }
        Self::current(movement, now)
    }
}

pub struct NavItem<'a> {
    pub name: &'a str,
    pub icon: Icon,
    pub status: &'a str,
}

pub fn navigation(
    ui: &mut Ui,
    id: Id,
    items: &[NavItem<'_>],
    selected: &mut usize,
    motion: &mut NavMotion,
    reduced_motion: bool,
) {
    if items.is_empty() {
        return;
    }
    ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt(id)
            .accessibility_role(egui::Role::TabList),
        |ui| {
            ui.ctx()
                .accesskit_node_builder(ui.unique_id(), |node| node.set_label("Navigation"));
            *selected = (*selected).min(items.len() - 1);
            let p = Palette::of(ui);
            let origin = ui.next_widget_position();
            let responses: Vec<_> = (0..items.len())
                .map(|index| {
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 36.0));
                    ui.interact(rect, ui.make_persistent_id(index), Sense::click())
                })
                .collect();
            for (index, response) in responses.iter().enumerate() {
                if response.clicked() {
                    *selected = index;
                }
                if response.has_focus() {
                    let direction = ui.input_mut(|input| {
                        if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                            -1
                        } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                            1
                        } else {
                            0
                        }
                    });
                    if direction != 0 {
                        *selected =
                            (index as isize + direction).rem_euclid(items.len() as isize) as usize;
                        responses[*selected].request_focus();
                    }
                }
            }
            for (index, (item, response)) in items.iter().zip(&responses).enumerate() {
                let rect = response.rect;
                let picked = *selected == index;
                let fill = match (picked, state(response)) {
                    (true, State::Pressed) => p.row_hover,
                    (true, State::Hover) => p.selected.lerp_to_gamma(p.row_hover, 0.45),
                    (true, _) | (_, State::Pressed) => p.selected,
                    (_, State::Hover) => p.row_hover,
                    _ => p.nav,
                };
                ui.painter().rect_filled(rect, 5, fill);
                item.icon.paint(
                    ui.painter(),
                    pos2(rect.left() + 24.0, rect.center().y),
                    p.ink,
                );
                let secondary = ui.painter().layout_no_wrap(
                    item.status.into(),
                    FontId::proportional(ty::SECONDARY),
                    p.ink_soft,
                );
                let label_rect = Rect::from_min_max(
                    pos2(rect.left() + 42.0, rect.top()),
                    pos2(
                        (rect.right() - secondary.size().x - 18.0).max(rect.left() + 42.0),
                        rect.bottom(),
                    ),
                );
                ui.painter().with_clip_rect(label_rect).text(
                    label_rect.left_center(),
                    Align2::LEFT_CENTER,
                    item.name,
                    FontId::proportional(ty::BODY),
                    p.ink,
                );
                ui.painter().galley(
                    pos2(
                        rect.right() - secondary.size().x - 10.0,
                        rect.center().y - secondary.size().y / 2.0,
                    ),
                    secondary,
                    p.ink_soft,
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::Tab,
                        response.enabled(),
                        picked,
                        item.name,
                    )
                });
                ui.ctx()
                    .accesskit_node_builder(response.id, |node| node.set_description(item.status));
                focus(ui, response);
            }
            let target = 18.0 + *selected as f32 * (36.0 + ui.spacing().item_spacing.y);
            let now = ui.input(|input| input.time);
            let y = motion.position(target, now, reduced_motion);
            if y != target {
                ui.ctx().request_repaint();
            }
            let mark = Rect::from_center_size(origin + vec2(3.5, y), vec2(3.0, 16.0));
            ui.painter().rect_filled(mark, 2, p.accent);
        },
    );
}
