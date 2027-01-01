//! Draws a keyboard. Used for heatmaps, the live view and the finger editor.

use eframe::egui::{
    Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::theme::Palette;
use crate::keyboard::{ISO_KEY, Keyboard, SPACE};

pub struct KeyPaint {
    /// `None` draws an empty key with a dashed look, meaning "no data".
    pub fill: Option<Color32>,
    pub caption: String,
    pub outline: bool,
}

/// Draws the keyboard and returns the index of a clicked key.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    keyboard: &Keyboard,
    max_width: f32,
    interactive: bool,
    paint: impl Fn(usize) -> KeyPaint,
) -> Option<usize> {
    let units = keyboard.keys.iter().map(|k| k.x + k.w).fold(1.0, f32::max);
    let unit = (ui.available_width().min(max_width) / units).floor().max(14.0);
    let (area, _) = ui.allocate_exact_size(vec2(unit * units, unit * 5.0), Sense::hover());
    let mut clicked = None;
    for (i, key) in keyboard.keys.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(area.left() + key.x * unit, area.top() + key.y * unit),
            Vec2::new(key.w * unit, unit),
        )
        .shrink(unit * 0.04 + 0.5);
        let k = paint(i);
        let fill = k.fill.unwrap_or(Color32::TRANSPARENT);
        let ink = k.fill.map_or(p.muted, Palette::on);
        let mut stroke = Stroke::new(1.0, p.line);
        if interactive {
            let name = if i == SPACE { "Space".to_owned() } else { key.base.to_string() };
            let r = ui.interact(rect, ui.make_persistent_id(("key", i)), Sense::click());
            r.widget_info(|| {
                let text = format!("{name} {}", k.caption);
                eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Button, true, text)
            });
            if r.hovered() || r.has_focus() {
                stroke = Stroke::new(2.0, p.text);
            }
            if r.clicked() {
                clicked = Some(i);
            }
        }
        if k.outline {
            stroke = Stroke::new(2.5, p.accent);
        }
        let painter = ui.painter();
        painter.rect(rect, 4.0, fill, stroke, StrokeKind::Inside);
        let label = match i {
            SPACE => "Space".to_owned(),
            _ if key.base.is_alphabetic() => key.base.to_uppercase().collect(),
            _ => key.base.to_string(),
        };
        let small = k.caption.is_empty();
        let at = if small { rect.center() } else { rect.center() - vec2(0.0, unit * 0.15) };
        painter.text(at, Align2::CENTER_CENTER, label, FontId::proportional(unit * 0.32), ink);
        if (i < SPACE || i == ISO_KEY) && !key.base.is_alphabetic() && small {
            let corner = rect.right_top() + vec2(-unit * 0.1, unit * 0.06);
            painter.text(
                corner,
                Align2::RIGHT_TOP,
                key.shift,
                FontId::proportional(unit * 0.22),
                ink,
            );
        }
        if !small {
            painter.text(
                rect.center() + vec2(0.0, unit * 0.24),
                Align2::CENTER_CENTER,
                k.caption,
                FontId::proportional((unit * 0.22).max(8.0)),
                ink,
            );
        }
    }
    clicked
}
