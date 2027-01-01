//! Line and bar charts drawn with the egui painter. One y axis, labelled units, hover values.

use eframe::egui::{
    Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2,
};

use super::theme::Palette;

pub struct Series<'a> {
    pub name: &'a str,
    /// Sorted by x.
    pub points: Vec<[f64; 2]>,
    pub color: Color32,
}

pub struct LineChart<'a> {
    pub title: &'a str,
    /// Shown after the title, e.g. "WPM, sampled every second".
    pub unit: &'a str,
    pub series: Vec<Series<'a>>,
    /// Vertical marks with a count, used for error events.
    pub events: Vec<(f64, u32)>,
    pub x_label: &'a dyn Fn(f64) -> String,
    pub height: f32,
    /// Fixed bounds, e.g. 0 to 100 for percentages that need context.
    pub y_range: Option<(f64, f64)>,
}

/// Rounds a step up to 1, 2 or 5 times a power of ten.
fn nice_step(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let base = 10f64.powf(raw.log10().floor());
    let f = raw / base;
    base * if f <= 1.0 {
        1.0
    } else if f <= 2.0 {
        2.0
    } else if f <= 5.0 {
        5.0
    } else {
        10.0
    }
}

fn bounds(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    values
        .filter(|v| v.is_finite())
        .fold(None, |b, v| Some(b.map_or((v, v), |(lo, hi): (f64, f64)| (lo.min(v), hi.max(v)))))
}

fn tick_text(v: f64, step: f64) -> String {
    if step < 1.0 { format!("{v:.1}") } else { format!("{v:.0}") }
}

impl LineChart<'_> {
    pub fn show(&self, ui: &mut Ui, p: &Palette) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(self.title).strong());
            ui.label(RichText::new(self.unit).color(p.muted));
            if self.series.len() > 1 || !self.events.is_empty() {
                for s in &self.series {
                    swatch(ui, s.color);
                    ui.label(RichText::new(s.name).size(12.5));
                }
                if !self.events.is_empty() {
                    swatch(ui, p.incorrect);
                    ui.label(RichText::new("Errors").size(12.5));
                }
            }
        });
        let all = || self.series.iter().flat_map(|s| s.points.iter());
        let (Some(x), Some(y)) = (bounds(all().map(|v| v[0])), bounds(all().map(|v| v[1]))) else {
            ui.label(RichText::new("No data for this selection yet.").color(p.muted));
            return;
        };
        let (y0, y1) = self.y_range.unwrap_or(y);
        let step = nice_step(((y1 - y0).max(1.0)) / 4.0);
        let (y0, y1) = match self.y_range {
            Some(r) => r,
            None => (
                (y0 / step).floor() * step,
                ((y1 / step).ceil() * step).max((y0 / step).floor() * step + step),
            ),
        };
        let (x0, x1) = if x.1 > x.0 { x } else { (x.0 - 0.5, x.0 + 0.5) };

        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), self.height), Sense::hover());
        let plot = Rect::from_min_max(rect.min + vec2(40.0, 8.0), rect.max - vec2(12.0, 22.0));
        let painter = ui.painter_at(rect.expand(2.0));
        let font = FontId::proportional(11.5);
        let to = |v: &[f64; 2]| {
            pos2(
                plot.left() + ((v[0] - x0) / (x1 - x0)) as f32 * plot.width(),
                plot.bottom() - ((v[1].clamp(y0, y1) - y0) / (y1 - y0)) as f32 * plot.height(),
            )
        };

        let mut tick = (y0 / step).ceil() * step;
        while tick <= y1 + step * 0.01 {
            let y = to(&[x0, tick]).y;
            painter.hline(plot.x_range(), y, Stroke::new(1.0, p.line));
            painter.text(
                pos2(plot.left() - 6.0, y),
                Align2::RIGHT_CENTER,
                tick_text(tick, step),
                font.clone(),
                p.muted,
            );
            tick += step;
        }
        for (t, align) in
            [(0.0, Align2::LEFT_TOP), (0.5, Align2::CENTER_TOP), (1.0, Align2::RIGHT_TOP)]
        {
            if x.1 <= x.0 && t != 0.5 {
                continue;
            }
            let text = (self.x_label)(x0 + (x1 - x0) * t);
            let at = pos2(plot.left() + plot.width() * t as f32, plot.bottom() + 5.0);
            painter.text(at, align, text, font.clone(), p.muted);
        }
        for (t, n) in &self.events {
            let x = to(&[*t, y0]).x;
            let h = (6.0 + 3.0 * *n as f32).min(18.0);
            painter.vline(x, plot.bottom() - h..=plot.bottom(), Stroke::new(2.0, p.incorrect));
        }
        for s in &self.series {
            let points: Vec<Pos2> = s.points.iter().filter(|v| v[1].is_finite()).map(to).collect();
            // Few points are measurements worth seeing one by one.
            if points.len() <= 40 {
                painter.extend(points.iter().map(|c| Shape::circle_filled(*c, 3.0, s.color)));
            }
            if points.len() > 1 {
                painter.add(Shape::line(points, Stroke::new(2.0, s.color)));
            }
        }

        if let Some(pointer) = response.hover_pos() {
            let at = x0 + f64::from((pointer.x - plot.left()) / plot.width()) * (x1 - x0);
            let nearest = |s: &Series<'_>| {
                s.points
                    .iter()
                    .min_by(|a, b| (a[0] - at).abs().total_cmp(&(b[0] - at).abs()))
                    .copied()
            };
            if let Some(first) = self.series.iter().find_map(nearest) {
                let x = to(&first).x;
                painter.vline(x, plot.y_range(), Stroke::new(1.0, p.muted));
                for s in &self.series {
                    if let Some(v) = nearest(s) {
                        painter.circle(to(&v), 4.0, s.color, Stroke::new(2.0, p.background));
                    }
                }
                response.on_hover_ui_at_pointer(|ui| {
                    ui.label(RichText::new((self.x_label)(first[0])).color(p.muted));
                    for s in &self.series {
                        if let Some(v) = nearest(s) {
                            ui.label(format!("{}: {:.1}", s.name, v[1]));
                        }
                    }
                });
            }
        }
    }
}

fn swatch(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    ui.painter().rect_filled(rect.shrink2(vec2(0.0, 4.5)), 1.0, color);
}

/// Vertical bars with a label under every `label_every`-th bar.
pub fn bars(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    unit: &str,
    values: &[(String, f64)],
    label_every: usize,
    height: f32,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(title).strong());
        ui.label(RichText::new(unit).color(p.muted));
    });
    let max = values.iter().map(|v| v.1).fold(0.0, f64::max);
    if max <= 0.0 {
        ui.label(RichText::new("No data for this selection yet.").color(p.muted));
        return;
    }
    let step = nice_step(max / 3.0);
    let top = (max / step).ceil() * step;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let plot = Rect::from_min_max(rect.min + vec2(40.0, 8.0), rect.max - vec2(12.0, 22.0));
    let painter = ui.painter_at(rect.expand(2.0));
    let font = FontId::proportional(11.5);
    let mut tick = 0.0;
    while tick <= top + step * 0.01 {
        let y = plot.bottom() - (tick / top) as f32 * plot.height();
        painter.hline(plot.x_range(), y, Stroke::new(1.0, p.line));
        painter.text(
            pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            tick_text(tick, step),
            font.clone(),
            p.muted,
        );
        tick += step;
    }
    let slot = plot.width() / values.len() as f32;
    let width = (slot - 2.0).clamp(1.0, 36.0);
    for (i, (label, v)) in values.iter().enumerate() {
        let x = plot.left() + slot * (i as f32 + 0.5);
        let h = (v / top) as f32 * plot.height();
        let bar = Rect::from_min_max(
            pos2(x - width / 2.0, plot.bottom() - h),
            pos2(x + width / 2.0, plot.bottom()),
        );
        painter.rect_filled(bar, 2.0, p.series[0]);
        if label_every > 0 && i % label_every == 0 {
            painter.text(
                pos2(x, plot.bottom() + 5.0),
                Align2::CENTER_TOP,
                label,
                font.clone(),
                p.muted,
            );
        }
    }
    if let Some(pointer) = response.hover_pos() {
        let i = ((pointer.x - plot.left()) / slot).floor();
        if i >= 0.0
            && let Some((label, v)) = values.get(i as usize)
        {
            response.on_hover_ui_at_pointer(|ui| {
                ui.label(format!("{label}: {v:.1}"));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_round() {
        assert_eq!(nice_step(23.0), 50.0);
        assert_eq!(nice_step(1.0), 1.0);
        assert!((nice_step(0.13) - 0.2).abs() < 1e-9);
        assert_eq!(nice_step(0.0), 1.0);
        assert_eq!(nice_step(f64::NAN), 1.0);
    }

    #[test]
    fn bounds_skip_invalid_values() {
        assert_eq!(bounds([1.0, f64::NAN, -2.0].into_iter()), Some((-2.0, 1.0)));
        assert_eq!(bounds([].into_iter()), None);
    }
}
