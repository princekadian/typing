//! The typing screen: input handling, text rendering and the end of a session.

use std::ops::Range;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, Event, EventFilter, FontId, Frame, Id, ImeEvent, Key, Margin, Rect,
    RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    output::IMEOutput,
    pos2,
    text::{CCursor, LayoutJob, TextFormat},
    vec2,
};

use super::app::{App, Msg, Page};
use super::keyboard_view::{self, KeyPaint};
use super::results::Outcome;
use super::theme::{self, Palette};
use crate::analytics::stats;
use crate::audio::Cue;
use crate::config::settings::{
    Appearance, CursorStyle, FocusLoss, ScrollMode, Settings, TextAlign,
};
use crate::config::shortcuts::Action;
use crate::core::engine::{Cell, CellState, Engine, EngineOptions, Phase, Target};
use crate::core::metrics;
use crate::db::repository::{Detail, MIN_RANKED_ACCURACY, MIN_RANKED_SECONDS};
use crate::db::unix_now;
use crate::keyboard::FINGER_NAMES;
use crate::session::{Content, Limit, Mode, Summary, TestConfig};
use crate::training::generator::{Generator, Targets};

/// Text kept ready in front of the cursor of a timed test, in characters.
const LOOKAHEAD: usize = 400;
/// Abandoned attempts shorter than this are not worth a history entry.
const MIN_SAVED_ATTEMPTS: u32 = 10;

/// Everything needed to produce the same exercise again.
#[derive(Clone, Debug)]
pub struct Recipe {
    pub config: TestConfig,
    pub seed: u64,
    pub targets: Targets,
    pub tokens: Vec<String>,
    /// Text of a custom exercise.
    pub custom: Option<String>,
    /// The user picked the targets or text, so a new test keeps them.
    pub keep: bool,
    pub plan_step: Option<usize>,
}

pub struct Live {
    pub recipe: Recipe,
    pub engine: Engine,
    generator: Generator,
    started_at: i64,
    /// Zero point of the engine clock.
    base: Instant,
    /// Set while a countdown runs or is about to start.
    countdown: Option<Instant>,
    /// Start the clock without waiting for input.
    start_now: bool,
    last_input: Instant,
    last_key: Option<(&'static str, bool)>,
    view: TextView,
}

impl Live {
    pub fn new(recipe: Recipe, s: &Settings) -> Self {
        let c = &recipe.config;
        let practice = c.mode == Mode::Practice;
        let options = EngineOptions {
            allow_backspace: s.typing.allow_backspace && !c.no_backspace,
            allow_navigation: s.typing.allow_navigation && practice,
            stop_on_error: s.typing.stop_on_error || c.strict,
            extras: s.typing.extras,
            space_skips_word: s.typing.space_skips_word,
            time_limit: match c.limit {
                Limit::Seconds(n) => Some(Duration::from_secs(u64::from(n))),
                _ => None,
            },
        };
        let mut generator =
            Generator::new(c.clone(), recipe.seed, recipe.targets.clone(), recipe.custom.clone());
        let engine = Engine::new(&generator.initial(), options);
        let now = Instant::now();
        let countdown = (s.typing.countdown > 0)
            .then(|| now + Duration::from_secs(u64::from(s.typing.countdown)));
        Self {
            engine,
            generator,
            started_at: unix_now(),
            base: now,
            countdown,
            start_now: !s.typing.start_on_input || countdown.is_some(),
            last_input: now,
            last_key: None,
            view: TextView::default(),
            recipe,
        }
    }

    fn at(&self, t: Instant) -> Duration {
        t.saturating_duration_since(self.base)
    }

    pub fn is_running(&self) -> bool {
        self.engine.phase() == Phase::Running
    }

    fn expects(&self, g: &str) -> bool {
        self.engine.target.get(self.engine.cursor()) == g
    }

    /// Tab belongs to the text here, not to a shortcut.
    pub fn expects_tab(&self) -> bool {
        self.expects("\t") && !self.engine.is_over()
    }

    fn extend(&mut self) {
        let timed = matches!(self.recipe.config.limit, Limit::Seconds(_));
        while timed && self.engine.target.len() < self.engine.cursor() + LOOKAHEAD {
            let more = self.generator.more();
            if more.trim().is_empty() {
                break;
            }
            self.engine.extend(&more);
        }
    }
}

// Text layout

/// What is drawn for a character of the text.
fn shown(g: &str) -> &str {
    match g {
        "\n" | "\r\n" => "↵",
        "\t" => "→   ",
        g => g,
    }
}

/// Splits `from..` into lines no wider than `width`. Lines break after spaces, and inside words
/// only when a word is longer than a line or `words` is off.
fn wrap(
    target: &Target,
    cells: &[Cell],
    from: usize,
    width: f32,
    words: bool,
    measure: &mut dyn FnMut(&str) -> f32,
) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let (mut start, mut x) = (from, 0.0);
    // Position after the last space, and the width up to there.
    let mut space: Option<(usize, f32)> = None;
    for i in from..target.len() {
        let g = target.get(i);
        let extras: f32 = cells.get(i).map_or(0.0, |c| c.extras.iter().map(|e| measure(e)).sum());
        let w = measure(shown(g)) + extras;
        // A space may hang over the edge.
        if x + w > width && i > start && !target.is_space(i) {
            let (at, used) = space.filter(|_| words).unwrap_or((i, x));
            lines.push(start..at);
            (start, x, space) = (at, x - used, None);
        }
        x += w;
        if g.contains('\n') {
            lines.push(start..i + 1);
            (start, x, space) = (i + 1, 0.0, None);
        } else if target.is_space(i) {
            space = Some((i + 1, x));
        }
    }
    if start < target.len() {
        lines.push(start..target.len());
    }
    lines
}

#[derive(Default)]
struct TextView {
    lines: Vec<Range<usize>>,
    /// Font, width, wrapping. A change lays out everything again.
    key: Option<(FontId, f32, f32, bool)>,
    len: usize,
    extras: usize,
    cursor_x: Option<(usize, f32)>,
    top: Option<f32>,
}

impl TextView {
    fn line_of(&self, pos: usize) -> usize {
        self.lines.partition_point(|l| l.end <= pos).min(self.lines.len().saturating_sub(1))
    }

    fn layout(&mut self, ui: &Ui, engine: &Engine, key: (FontId, f32, f32, bool)) {
        let (font, width, spacing, words) = key.clone();
        let cells = engine.cells();
        let cursor = engine.cursor();
        let extras = cells.get(cursor).map_or(0, |c| c.extras.len());
        let fresh = self.key.as_ref() != Some(&key);
        if !fresh && self.len == engine.target.len() && self.extras == extras {
            return;
        }
        // Lines before the cursor never move, so long texts stay cheap.
        let keep = if fresh { 0 } else { self.line_of(cursor).saturating_sub(1) };
        let from = self.lines.get(keep).map_or(0, |l| l.start);
        let from = if fresh { 0 } else { from };
        self.lines.truncate(keep);
        let rest = ui.fonts_mut(|f| {
            let mut measure =
                |s: &str| s.chars().map(|c| f.glyph_width(&font, c) + spacing).sum::<f32>();
            wrap(&engine.target, cells, from, width, words, &mut measure)
        });
        self.lines.extend(rest);
        (self.key, self.len, self.extras) = (Some(key), engine.target.len(), extras);
    }
}

/// Moves a value towards its goal, independent of the frame rate. Returns true while moving.
fn ease(value: &mut f32, goal: f32, dt: f32, seconds: f32) -> bool {
    *value += (goal - *value) * (1.0 - (-dt * 4.0 / seconds).exp());
    if (goal - *value).abs() < 0.3 {
        *value = goal;
    }
    *value != goal
}

/// One displayed line with the offset of every position in characters.
struct LineJob {
    job: LayoutJob,
    offsets: Vec<usize>,
}

fn line_job(
    engine: &Engine,
    line: Range<usize>,
    base: &TextFormat,
    p: &Palette,
    blind: bool,
) -> LineJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut offsets = Vec::with_capacity(line.len() + 1);
    let mut count = 0;
    let mut run = String::new();
    let mut style: Option<(CellState, bool)> = None;
    let format = |(state, space): (CellState, bool)| {
        let mut f = base.clone();
        f.color = match state {
            CellState::Untyped => p.untyped,
            _ if blind => p.correct,
            CellState::Correct => p.correct,
            // Underlined as well, so that color is not the only sign.
            CellState::Incorrect => {
                f.underline = Stroke::new(2.0, p.incorrect);
                if space {
                    f.background = theme::mix(p.background, p.incorrect, 0.35);
                }
                p.incorrect
            }
            CellState::Corrected => {
                f.underline = Stroke::new(1.0, theme::mix(p.background, p.corrected, 0.6));
                p.corrected
            }
        };
        f
    };
    for i in line {
        let cell = &engine.cells()[i];
        if !blind && !cell.extras.is_empty() {
            if let Some(s) = style.take() {
                job.append(&run, 0.0, format(s));
                run.clear();
            }
            let text = cell.extras.concat();
            let mut f = format((CellState::Incorrect, false));
            f.strikethrough = Stroke::new(1.0, p.incorrect);
            job.append(&text, 0.0, f);
            count += text.chars().count();
        }
        offsets.push(count);
        let g = engine.target.get(i);
        // Line breaks and tabs need a visible sign only while they are still ahead.
        let next =
            Some((cell.state, engine.target.is_space(i) && cell.state == CellState::Incorrect));
        if style != next {
            if let Some(s) = style {
                job.append(&run, 0.0, format(s));
                run.clear();
            }
            style = next;
        }
        run.push_str(shown(g));
        count += shown(g).chars().count();
    }
    if let Some(s) = style {
        job.append(&run, 0.0, format(s));
    }
    offsets.push(count);
    LineJob { job, offsets }
}

// Screen

impl App {
    pub(super) fn typing_page(&mut self, ui: &mut Ui) {
        let Some(mut live) = self.live.take() else {
            self.page = Page::Dashboard;
            return;
        };
        let ctx = ui.ctx().clone();
        let now = Instant::now().max(self.input_time);
        let focused = ctx.input(|i| i.focused);
        if live.countdown.is_some_and(|t| now >= t) {
            live.countdown = None;
        }
        if live.start_now && live.countdown.is_none() && focused {
            live.start_now = false;
            live.engine.start(live.at(now));
        }
        if !focused && live.is_running() {
            match self.settings.typing.focus_loss {
                FocusLoss::Pause => live.engine.pause(live.at(now)),
                FocusLoss::Cancel => live.engine.cancel(live.at(now)),
                FocusLoss::Continue => {}
            }
        }
        if self.confirm.is_none() {
            self.type_events(&ctx, &mut live);
        }
        live.engine.tick(live.at(now));
        match live.engine.phase() {
            Phase::Finished => {
                self.complete(live);
                return self.page(ui);
            }
            Phase::Cancelled => {
                self.live = Some(live);
                self.leave_test();
                return self.page(ui);
            }
            _ => live.extend(),
        }
        self.schedule(&ctx, &live, now, focused);
        self.draw_typing(ui, &mut live, now);
        self.live = Some(live);
    }

    fn type_events(&mut self, ctx: &egui::Context, live: &mut Live) {
        let events = ctx.input(|i| i.events.clone());
        let is_text = |e: &Event| matches!(e, Event::Text(_) | Event::Ime(ImeEvent::Commit(_)));
        // Keys that arrive in one frame were pressed since the previous one.
        let texts = events.iter().filter(|e| is_text(e)).count() as u32;
        let span = self
            .input_time
            .saturating_duration_since(self.previous_input)
            .min(Duration::from_millis(16));
        let mut seen = 0;
        for event in events {
            if is_text(&event) {
                seen += 1;
            }
            let instant = self.input_time - span * (texts - seen.min(texts)) / texts.max(1);
            let now = live.at(instant);
            if live.countdown.is_some() {
                continue;
            }
            if live.engine.phase() == Phase::Paused {
                if matches!(event, Event::Key { key: Key::Space | Key::Enter, pressed: true, .. }) {
                    live.engine.resume(now);
                    // The key that resumes is not part of the text.
                    live.last_key = Some(("", true));
                }
                continue;
            }
            let before = live.engine.counters();
            match event {
                Event::Key { key, physical_key, pressed: true, repeat, modifiers, .. } => {
                    live.last_key = Some((physical_key.unwrap_or(key).name(), repeat));
                    let word = modifiers.command || modifiers.alt;
                    let skip = repeat && self.settings.typing.ignore_repeat;
                    match key {
                        Key::Backspace => live.engine.backspace(word, now),
                        Key::ArrowLeft => live.engine.move_left(word, now),
                        Key::ArrowRight => live.engine.move_right(word, now),
                        Key::Enter if !skip && live.engine.target.text().contains('\n') => {
                            live.engine.input("\n", Some("Enter"), now);
                        }
                        Key::Tab if !skip && live.expects_tab() => {
                            live.engine.input("\t", Some("Tab"), now);
                        }
                        _ => {}
                    }
                }
                Event::Text(text) => {
                    let (key, repeat) =
                        live.last_key.take().map_or((None, false), |(k, r)| (Some(k), r));
                    let resumed = key == Some("");
                    if !resumed && !(repeat && self.settings.typing.ignore_repeat) {
                        live.engine.input(&text, key, now);
                    }
                }
                Event::Ime(ImeEvent::Commit(text)) => live.engine.input(&text, None, now),
                Event::Paste(text) => {
                    if live.recipe.config.mode == Mode::Practice && self.settings.typing.allow_paste
                    {
                        live.engine.paste(&text, now);
                    } else {
                        self.notify(
                            "Pasting is off. It can be allowed for practice in the settings.",
                            false,
                        );
                    }
                }
                _ => {}
            }
            let after = live.engine.counters();
            if after != before {
                live.last_input = instant;
            }
            if after.attempts > before.attempts
                && let Some(audio) = &self.audio
            {
                let s = &self.settings.sound;
                let wrong = after.correct_attempts == before.correct_attempts;
                if wrong && s.errors && !live.recipe.config.blind {
                    audio.play(Cue::Error, s.error_volume);
                } else if s.keys {
                    audio.play(Cue::Key, s.key_volume);
                }
            }
        }
    }

    /// Asks for the next frame only when something on screen will change by itself.
    fn schedule(&self, ctx: &egui::Context, live: &Live, now: Instant, focused: bool) {
        let perf = &self.settings.performance;
        if let Some(t) = live.countdown {
            let left = t - now;
            return ctx
                .request_repaint_after(Duration::from_millis(left.subsec_millis() as u64 + 5));
        }
        if self.settings.cursor.blink && !live.is_running() && focused {
            ctx.request_repaint_after(Duration::from_millis(u64::from(
                self.settings.cursor.blink_ms,
            )));
        }
        if !live.is_running() || (!focused && !perf.background_updates) {
            return;
        }
        let t = &self.settings.typing;
        let mut wait = Duration::from_millis(match (perf.low_power, live.recipe.config.pace) {
            (true, _) => 1000,
            (false, true) => 50,
            (false, false) => 250,
        });
        match live.engine.options.time_limit {
            Some(limit) => wait = wait.min(limit.saturating_sub(live.engine.elapsed(live.at(now)))),
            None if !(t.show_wpm || t.show_timer || live.recipe.config.pace) => return,
            None => {}
        }
        ctx.request_repaint_after(wait);
    }

    fn animate(&self, ctx: &egui::Context) {
        match self.settings.performance.fps_limit {
            0 => ctx.request_repaint(),
            n => ctx.request_repaint_after(Duration::from_secs_f32(1.0 / f32::from(n))),
        }
    }

    fn header(&self, ui: &mut Ui, live: &Live, now: Instant) {
        let (p, t) = (self.palette, &self.settings.typing);
        let engine = &live.engine;
        let elapsed = engine.elapsed(live.at(now));
        let c = engine.counters();
        let mut items: Vec<(String, &str)> = Vec::new();
        if t.show_timer {
            let secs = match engine.options.time_limit {
                Some(limit) => limit.saturating_sub(elapsed).as_secs_f64().ceil() as u64,
                None => elapsed.as_secs(),
            };
            items.push((format!("{}:{:02}", secs / 60, secs % 60), "time"));
        }
        if t.show_wpm {
            let s = elapsed.as_secs_f64();
            let text = if s < 1.5 {
                "–".into()
            } else {
                format!("{:.0}", metrics::wpm(c.matched as f64, s))
            };
            items.push((text, "WPM"));
        }
        if t.show_accuracy && !live.recipe.config.blind {
            let text = if c.attempts == 0 {
                "–".into()
            } else {
                format!("{:.0}%", metrics::percent(c.correct_attempts as f64, c.attempts as f64))
            };
            items.push((text, "accuracy"));
        }
        if t.show_progress && engine.options.time_limit.is_none() {
            let text = format!(
                "{:.0}%",
                metrics::percent(engine.cursor() as f64, engine.target.len() as f64)
            );
            items.push((text, "done"));
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for (value, label) in items {
                ui.label(RichText::new(value).size(21.0).color(p.accent));
                ui.label(RichText::new(label).size(12.5).color(p.muted));
                ui.add_space(18.0);
            }
        });
    }

    fn draw_typing(&mut self, ui: &mut Ui, live: &mut Live, now: Instant) {
        let p = self.palette;
        let a = self.settings.appearance.clone();
        let frame = Frame::new().fill(p.background).inner_margin(Margin::symmetric(36, 24));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let font = theme::typing_font(a.font_size);
            let line_height = (a.font_size * a.line_spacing).round();
            let digit = ui.fonts_mut(|f| f.glyph_width(&font, '0')) + a.letter_spacing;
            let width = (digit * f32::from(a.text_width)).min(ui.available_width());
            let area = ui.available_rect_before_wrap();
            let keyboard_height = if self.settings.typing.show_keyboard { 230.0 } else { 0.0 };
            let room = area.height() - 130.0 - keyboard_height;
            let lines = f32::from(self.settings.typing.visible_lines)
                .min((room / line_height).floor())
                .max(1.0);
            let text_height = lines * line_height;

            let left = match a.align {
                TextAlign::Left => area.left(),
                TextAlign::Center => (area.center().x - width / 2.0).max(area.left()),
            };
            let block = 46.0 + text_height + keyboard_height;
            let top = (area.top() + (area.height() - block) * 0.42).max(area.top());
            let column = Rect::from_min_size(pos2(left, top), vec2(width, block));
            let mut header = ui.new_child(egui::UiBuilder::new().max_rect(column));
            header.label(RichText::new(live.recipe.config.label()).size(12.5).color(p.muted));
            self.header(&mut header, live, now);
            let text_rect = Rect::from_min_size(pos2(left, top + 62.0), vec2(width, text_height));
            self.draw_text(ui, live, now, &a, text_rect, font, line_height);

            if self.settings.typing.show_keyboard {
                let below = Rect::from_min_size(
                    pos2(left, text_rect.bottom() + 24.0),
                    vec2(width, keyboard_height),
                );
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(below));
                self.draw_next_key(&mut child, live);
            }
            if !live.is_running() {
                let keys = &self.settings.shortcuts;
                let hint = format!(
                    "{}: restart    {}: new text    {}: leave",
                    keys.text(Action::Restart).replace(", ", " then "),
                    keys.text(Action::NewTest),
                    keys.text(Action::Cancel),
                );
                let at = pos2(area.center().x, area.bottom());
                ui.painter().text(
                    at,
                    Align2::CENTER_BOTTOM,
                    hint,
                    FontId::proportional(12.5),
                    p.muted,
                );
            }
        });
    }

    #[expect(clippy::too_many_arguments, reason = "plain geometry, used once")]
    fn draw_text(
        &self,
        ui: &mut Ui,
        live: &mut Live,
        now: Instant,
        a: &Appearance,
        rect: Rect,
        font: FontId,
        line_height: f32,
    ) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        let id = Id::unique("typing area");
        let response = ui.interact(rect.expand(12.0), id, Sense::click());
        if self.confirm.is_none() && !response.has_focus() {
            response.request_focus();
        }
        ctx.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
        if response.clicked() && live.engine.phase() == Phase::Paused {
            live.engine.resume(live.at(now));
        }

        let key = (font.clone(), rect.width(), a.letter_spacing, self.settings.typing.wrap_words);
        live.view.layout(ui, &live.engine, key);
        let engine = &live.engine;
        let cursor = engine.cursor();
        let cursor_line = live.view.line_of(cursor);
        let rows = (rect.height() / line_height).round() as usize;
        let goal = match self.settings.typing.scroll {
            ScrollMode::Line => cursor_line.saturating_sub(usize::from(rows > 2)),
            ScrollMode::Page => cursor_line / rows.max(1) * rows.max(1),
        } as f32;

        let perf = &self.settings.performance;
        let motion = perf.animations && !perf.reduced_motion && !perf.low_power;
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let mut moving = false;
        let top = live.view.top.get_or_insert(goal);
        if motion {
            // Counted in lines, so scale up to compare in pixels.
            let mut px = *top * line_height;
            moving |= ease(&mut px, goal * line_height, dt, 0.16);
            *top = px / line_height;
        } else {
            *top = goal;
        }
        let top = *top;

        let base = TextFormat {
            font_id: font,
            extra_letter_spacing: a.letter_spacing,
            line_height: Some(line_height),
            ..Default::default()
        };
        let pace = (live.recipe.config.pace && live.is_running()).then(|| {
            let minutes = engine.elapsed(live.at(now)).as_secs_f64() / 60.0;
            (f64::from(self.settings.training.target_wpm) * 5.0 * minutes) as usize
        });
        let painter = ui.painter().with_clip_rect(rect.expand2(vec2(40.0, 1.0)));
        let paused = engine.phase() == Phase::Paused;
        let running = engine.phase() == Phase::Running;
        let first = top.floor().max(0.0) as usize;
        for (n, line) in live.view.lines.iter().enumerate().skip(first).take(rows + 1) {
            let y = rect.top() + (n as f32 - top) * line_height;
            let LineJob { job, offsets } =
                line_job(engine, line.clone(), &base, &p, live.recipe.config.blind);
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let cell = |pos: usize| {
                let i = (pos - line.start).min(offsets.len() - 1);
                let x = |o: usize| galley.pos_from_cursor(CCursor::new(o)).left();
                let end = offsets.get(i + 1).copied().unwrap_or(offsets[i] + 1);
                (rect.left() + x(offsets[i]), (x(end) - x(offsets[i])).max(base.font_id.size * 0.5))
            };
            if let Some(pos) = pace
                && line.contains(&pos)
            {
                let (x, w) = cell(pos);
                let mark = Rect::from_min_size(pos2(x, y + line_height - 3.0), vec2(w, 3.0));
                painter.rect_filled(mark, 0.0, p.series[1]);
            }
            if n == cursor_line && !paused {
                let (goal_x, w) = cell(cursor);
                let (old_line, x) = live.view.cursor_x.get_or_insert((n, goal_x));
                if motion && self.settings.cursor.smooth && *old_line == n {
                    moving |= ease(x, goal_x, dt, 0.09);
                } else {
                    (*old_line, *x) = (n, goal_x);
                }
                let blink = u128::from(self.settings.cursor.blink_ms.max(1));
                let idle = now.saturating_duration_since(live.last_input).as_millis();
                let visible = !self.settings.cursor.blink
                    || running
                    || (idle / blink).is_multiple_of(2);
                let text_top = y + (line_height - base.font_id.size * 1.25) / 2.0;
                let full =
                    Rect::from_min_size(pos2(*x, text_top), vec2(w, base.font_id.size * 1.25));
                if visible {
                    match self.settings.cursor.style {
                        CursorStyle::Line => {
                            let bar = Rect::from_min_size(
                                full.min - vec2(1.5, 0.0),
                                vec2(2.5, full.height()),
                            );
                            painter.rect_filled(bar, 1.0, p.cursor);
                        }
                        CursorStyle::Block => {
                            painter.rect_filled(
                                full,
                                2.0,
                                theme::mix(p.background, p.cursor, 0.45),
                            );
                        }
                        CursorStyle::Underline => {
                            let bar = Rect::from_min_size(full.left_bottom(), vec2(w, 2.5));
                            painter.rect_filled(bar, 1.0, p.cursor);
                        }
                    }
                }
                ctx.output_mut(|o| {
                    o.ime = Some(IMEOutput {
                        purpose: Default::default(),
                        rect,
                        cursor_rect: full,
                        should_interrupt_composition: false,
                    });
                });
            }
            painter.galley(pos2(rect.left(), y), galley, p.text);
        }
        if moving {
            self.animate(&ctx);
        }

        let overlay = match live.countdown {
            Some(t) => {
                Some(format!("Starting in {}", t.saturating_duration_since(now).as_secs() + 1))
            }
            None if paused => Some("Paused. Press Space or click to continue.".to_owned()),
            None => None,
        };
        response.widget_info(|| {
            let end = (cursor + 200).min(engine.target.len());
            let text = format!("Type: {}", engine.target.slice(cursor, end));
            WidgetInfo::labeled(Role::Document, true, overlay.clone().unwrap_or(text))
        });
        if let Some(text) = overlay {
            let veil = Color32::from_rgba_unmultiplied(
                p.background.r(),
                p.background.g(),
                p.background.b(),
                215,
            );
            painter.rect_filled(rect.expand(6.0), 0.0, veil);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(20.0),
                p.text,
            );
        } else if response.has_focus() && self.settings.performance.low_power {
            painter.rect_stroke(
                rect.expand(6.0),
                4.0,
                Stroke::new(1.0, p.line),
                StrokeKind::Inside,
            );
        }
    }

    /// The keyboard with the next key outlined and its finger named.
    fn draw_next_key(&self, ui: &mut Ui, live: &Live) {
        let p = self.palette;
        let next = live.engine.target.get(live.engine.cursor()).chars().next();
        let found = next.and_then(|c| self.keyboard.find(c));
        keyboard_view::show(ui, &p, &self.keyboard, 620.0, false, |i| KeyPaint {
            fill: Some(theme::mix(p.background, p.text, 0.07)),
            caption: String::new(),
            outline: found.is_some_and(|(k, _)| k == i),
        });
        if let Some((k, shift)) = found {
            let finger = FINGER_NAMES.get(usize::from(self.keyboard.keys[k].finger)).unwrap_or(&"");
            let text = if shift { format!("{finger}, with Shift") } else { (*finger).to_owned() };
            ui.label(RichText::new(text).size(12.5).color(p.muted));
        }
    }

    pub fn pause_live(&mut self) {
        if let Some(live) = &mut self.live {
            let now = live.at(Instant::now());
            live.engine.pause(now);
        }
    }

    /// Drops the current attempt, keeping it in the history when that is wanted.
    pub(super) fn abandon(&mut self) {
        let Some(mut live) = self.live.take() else { return };
        let now = live.at(Instant::now());
        live.engine.cancel(now);
        if self.settings.typing.save_incomplete {
            let (summary, detail) = self.evaluate(&live);
            if summary.attempts >= MIN_SAVED_ATTEMPTS {
                self.change(move |repo, profile| {
                    repo.save_session(profile, &summary, &detail).map(|_| ())
                });
            }
        }
    }

    pub(super) fn leave_test(&mut self) {
        self.abandon();
        self.page = self.origin;
    }

    fn evaluate(&self, live: &Live) -> (Summary, Detail) {
        let (engine, config) = (&live.engine, &live.recipe.config);
        let m = metrics::compute(engine);
        let completed = engine.phase() == Phase::Finished;
        let unsaved_text = config.content == Content::Custom(0);
        let ranked = completed
            && !engine.assisted()
            && engine.pauses() == 0
            && m.duration_s >= MIN_RANKED_SECONDS
            && m.accuracy >= MIN_RANKED_ACCURACY
            && !unsaved_text
            && !matches!(config.content, Content::Drill(_));
        let summary = Summary {
            id: 0,
            started_at: live.started_at,
            config: config.clone(),
            layout: self.keyboard.name.clone(),
            targets: live.recipe.tokens.clone(),
            completed,
            ranked,
            wpm: m.wpm,
            raw_wpm: m.raw_wpm,
            accuracy: m.accuracy,
            consistency: m.consistency,
            duration_s: m.duration_s,
            attempts: m.attempts,
            errors: m.incorrect_attempts,
            backspaces: m.backspaces,
        };
        // Text that the user did not save as an exercise is never written to disk.
        let keep = self.settings.typing.keep_keystrokes && !unsaved_text;
        let detail = Detail {
            stats: stats::collect(engine, &self.keyboard),
            series: metrics::series(engine),
            histogram: metrics::interval_histogram(engine.events()),
            text: keep.then(|| engine.target.slice(0, engine.cursor()).to_owned()),
            keystrokes: keep.then(|| {
                let events = engine.events().iter();
                events
                    .map(|e| {
                        let ms = u32::try_from(e.t_us / 1000).unwrap_or(u32::MAX);
                        let typed = e.typed.as_deref().map(str::to_owned);
                        (ms, e.pos as u32, e.kind, typed, e.key.map(str::to_owned))
                    })
                    .collect()
            }),
            metrics: m,
        };
        (summary, detail)
    }

    fn complete(&mut self, live: Live) {
        if let Some(audio) = self.audio.as_ref().filter(|_| self.settings.sound.completion) {
            audio.play(Cue::Done, self.settings.sound.completion_volume);
        }
        let (summary, detail) = self.evaluate(&live);
        if summary.attempts == 0 {
            self.page = self.origin;
            return self.notify("Nothing was typed, so nothing was saved.", false);
        }
        let key = summary.config.key();
        let previous = self.data.records.iter().find(|r| r.config_key == key).map(|r| r.wpm);
        let profile = self.profile();
        let (s, d) = (summary.clone(), detail.clone());
        self.job(move |repo, out| {
            out.send(Msg::Saved(repo.save_session(profile, &s, &d)?));
            Ok(())
        });
        let step = live.recipe.plan_step;
        if let (Some(i), Some(mut plan)) = (step, self.data.plan.clone())
            && let Some(step) = plan.steps.get_mut(i)
        {
            step.done = true;
            self.save_plan(plan);
        } else {
            self.reload();
        }
        self.outcome = Some(Outcome { recipe: live.recipe, summary, detail, previous, id: None });
        self.page = Page::Results;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::settings::Theme;

    fn lines(text: &str, width: f32, words: bool) -> Vec<String> {
        let engine = Engine::new(text, EngineOptions::default());
        wrap(&engine.target, engine.cells(), 0, width, words, &mut |s| s.chars().count() as f32)
            .into_iter()
            .map(|r| engine.target.slice(r.start, r.end).to_owned())
            .collect()
    }

    #[test]
    fn lines_break_at_words() {
        assert_eq!(lines("the quick brown fox", 9.0, true), ["the quick ", "brown fox"]);
        assert_eq!(lines("the quick", 5.0, false), ["the q", "uick"]);
        assert_eq!(lines("abcdefgh ij", 4.0, true), ["abcd", "efgh ", "ij"]);
        assert_eq!(lines("a\nbc\n", 9.0, true), ["a\n", "bc\n"]);
        assert!(lines("", 9.0, true).is_empty());
    }

    #[test]
    fn lines_cover_the_text_without_gaps() {
        let text = "Some longer text, with\nbreaks and\ttabs and averyveryverylongwordindeed.";
        for width in 1..40 {
            for words in [true, false] {
                assert_eq!(lines(text, width as f32, words).concat(), text);
            }
        }
    }

    #[test]
    fn offsets_follow_extra_characters() {
        let mut e = Engine::new("ab cd", EngineOptions::default());
        e.input("abxy c", None, Duration::from_secs(1));
        let p = Palette::new(&Theme::builtin()[0]);
        let line = line_job(&e, 0..5, &TextFormat::default(), &p, false);
        assert_eq!(line.job.text, "abxy cd");
        assert_eq!(line.offsets, [0, 1, 4, 5, 6, 7]);
        let blind = line_job(&e, 0..5, &TextFormat::default(), &p, true);
        assert_eq!(blind.job.text, "ab cd");
    }

    #[test]
    fn easing_arrives() {
        let mut v = 0.0;
        let steps = (0..1000).take_while(|_| ease(&mut v, 100.0, 1.0 / 60.0, 0.1)).count();
        assert!(v == 100.0 && steps < 30, "{steps}");
    }
}
