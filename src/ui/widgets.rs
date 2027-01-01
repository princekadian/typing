//! Small building blocks shared by the pages.

use eframe::egui::{self, Align, Layout, Response, RichText, Ui, vec2};

use super::theme::Palette;

pub fn title(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.heading(text);
    ui.add_space(10.0);
}

pub fn section(ui: &mut Ui, text: &str) {
    ui.add_space(18.0);
    ui.label(RichText::new(text).size(15.5).strong());
    ui.add_space(2.0);
}

pub fn muted(ui: &mut Ui, p: &Palette, text: impl Into<String>) -> Response {
    ui.label(RichText::new(text).color(p.muted))
}

/// A number with its name below.
pub fn stat(ui: &mut Ui, p: &Palette, value: impl Into<String>, label: &str) -> Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(RichText::new(value).size(23.0));
        ui.label(RichText::new(label).size(12.5).color(p.muted));
    })
    .response
}

/// A row of statistics that wraps on narrow windows.
pub fn stats(ui: &mut Ui, p: &Palette, items: &[(String, &str)]) {
    let columns = ((ui.available_width() / 138.0) as usize).clamp(2, items.len().max(2));
    egui::Grid::new(("stats", items.first().map(|i| i.1)))
        .num_columns(columns)
        .min_col_width(118.0)
        .spacing(vec2(20.0, 14.0))
        .striped(false)
        .show(ui, |ui| {
            for (i, (value, label)) in items.iter().enumerate() {
                stat(ui, p, value, label);
                if (i + 1) % columns == 0 {
                    ui.end_row();
                }
            }
        });
}

/// The one prominent action of a page.
pub fn primary(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    let label = RichText::new(text).color(Palette::on(p.accent)).strong();
    ui.add(egui::Button::new(label).fill(p.accent))
}

/// A thin bar with its text beside it.
pub fn progress(ui: &mut Ui, p: &Palette, share: f64, text: &str) {
    ui.horizontal(|ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(260.0, 8.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, p.line);
        let mut done = rect;
        done.set_width(rect.width() * share.clamp(0.0, 1.0) as f32);
        painter.rect_filled(done, 4.0, p.accent);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, text));
        ui.label(text);
    });
}

/// A settings row: name on the left, control on the right.
pub fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let width = (ui.available_width() * 0.45).clamp(170.0, 300.0);
        let name = ui
            .allocate_ui_with_layout(
                vec2(width, 30.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_width(width);
                    ui.label(label)
                },
            )
            .inner;
        ui.label_inputs_by(name.id, add)
    })
    .inner
}

pub fn toggle(ui: &mut Ui, label: &str, value: &mut bool) -> Response {
    row(ui, label, |ui| {
        let text = if *value { "On" } else { "Off" };
        ui.checkbox(value, text)
    })
}

/// A drop-down over values with labels. Returns true when the value changed.
pub fn choose<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    options: &[T],
    label: impl Fn(&T) -> String,
) -> bool {
    let before = value.clone();
    egui::ComboBox::from_id_salt(id).selected_text(label(value)).show_ui(ui, |ui| {
        for o in options {
            ui.selectable_value(value, o.clone(), label(o));
        }
    });
    *value != before
}

/// Like [`choose`], with an entry that stands for "no filter".
pub fn choose_optional<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: &str,
    any: &str,
    value: &mut Option<T>,
    options: &[T],
    label: impl Fn(&T) -> String,
) -> bool {
    let mut all: Vec<Option<T>> = vec![None];
    all.extend(options.iter().cloned().map(Some));
    choose(ui, id, value, &all, |v| v.as_ref().map_or_else(|| any.to_owned(), &label))
}

/// Seconds as `1 h 5 min`, `3 min` or `42 s`.
pub fn duration(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    match (s / 3600, s / 60 % 60) {
        (0, 0) => format!("{s} s"),
        (0, m) if s % 60 == 0 || m >= 10 => format!("{m} min"),
        (0, m) => format!("{m} min {} s", s % 60),
        (h, m) => format!("{h} h {m} min"),
    }
}

pub fn date_time(at: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(at, 0)
        .earliest()
        .map_or_else(String::new, |t| t.format("%Y-%m-%d %H:%M").to_string())
}

pub fn date(at: i64) -> String {
    crate::db::local_day(at)
}

pub fn optional(v: Option<f64>, unit: &str) -> String {
    v.map_or_else(|| "–".into(), |v| format!("{v:.0}{unit}"))
}

/// Makes whitespace tokens visible.
pub fn show_token(t: &str) -> String {
    match t {
        " " => "Space".into(),
        "\n" => "Enter".into(),
        "\t" => "Tab".into(),
        t => t.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::duration;

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration(0.0), "0 s");
        assert_eq!(duration(60.0), "1 min");
        assert_eq!(duration(95.0), "1 min 35 s");
        assert_eq!(duration(3900.0), "1 h 5 min");
        assert_eq!(duration(-5.0), "0 s");
    }
}
