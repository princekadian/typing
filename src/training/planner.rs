//! Daily practice plans and the recommendation shown on the dashboard.

use serde::{Deserialize, Serialize};

use crate::content::Language;
use crate::core::metrics::mean;
use crate::session::{Content, Limit, Mode, Summary, TestConfig};
use crate::training::adaptive::{self, Ranking};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Goal {
    Speed,
    Accuracy,
    Consistency,
    LessBackspace,
    Punctuation,
    Endurance,
    NewLayout,
}

impl Goal {
    pub const ALL: [Self; 7] = [
        Self::Speed,
        Self::Accuracy,
        Self::Consistency,
        Self::LessBackspace,
        Self::Punctuation,
        Self::Endurance,
        Self::NewLayout,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Speed => "Reach the target speed",
            Self::Accuracy => "Hold the target accuracy",
            Self::Consistency => "Improve consistency",
            Self::LessBackspace => "Use backspace less",
            Self::Punctuation => "Improve punctuation",
            Self::Endurance => "Improve endurance",
            Self::NewLayout => "Learn a new layout",
        }
    }
}

/// How the text of a step is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepKind {
    Plain,
    WeakKeys,
    WeakCombinations,
    LayoutDrill,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub name: String,
    pub kind: StepKind,
    pub config: TestConfig,
    #[serde(default)]
    pub done: bool,
}

impl Step {
    pub fn seconds(&self) -> u32 {
        match self.config.limit {
            Limit::Seconds(s) => s,
            _ => 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// Local date, `YYYY-MM-DD`.
    pub day: String,
    pub minutes: u32,
    pub steps: Vec<Step>,
}

/// What the planner needs to know about the typist.
#[derive(Clone, Debug)]
pub struct Situation {
    pub wpm: Option<f64>,
    pub level: u8,
    pub weak_keys: bool,
    pub weak_combinations: bool,
    pub goals: Vec<Goal>,
    pub language: Language,
    pub target_accuracy: u8,
}

/// Splits the time in the proportions 2:4:3:3:2:1 and adapts each part to the typist.
pub fn plan(day: &str, minutes: u32, s: &Situation) -> Plan {
    let minutes = minutes.clamp(1, 240);
    let wants = |g: Goal| s.goals.contains(&g);
    let fast = s.wpm.is_some_and(|w| w >= 80.0);
    let base = TestConfig {
        mode: Mode::Practice,
        language: s.language,
        difficulty: s.level,
        ..Default::default()
    };
    let graded = TestConfig { mode: Mode::Adaptive, content: Content::Weak, ..base.clone() };

    // Fast typists need less warm-up; the time goes to speed work.
    let (warm, speed) = if fast { (1, 3) } else { (2, 2) };
    let mut parts: Vec<(u32, &str, StepKind, TestConfig)> =
        vec![(warm, "Warm-up", StepKind::Plain, base.clone())];

    if wants(Goal::NewLayout) {
        parts.push((4, "Layout drill", StepKind::LayoutDrill, base.clone()));
    } else if s.weak_keys {
        parts.push((4, "Weak keys", StepKind::WeakKeys, graded.clone()));
    } else {
        // Without evidence, varied text is the fastest way to collect some.
        let mixed = TestConfig { content: Content::Sentences, ..base.clone() };
        parts.push((4, "Varied text", StepKind::Plain, mixed));
    }
    if s.weak_combinations {
        parts.push((3, "Weak combinations", StepKind::WeakCombinations, graded));
    } else {
        let content = if fast { Content::Advanced } else { Content::Random };
        parts.push((3, "Vocabulary", StepKind::Plain, TestConfig { content, ..base.clone() }));
    }
    parts.push((
        3,
        "Accuracy",
        StepKind::Plain,
        TestConfig {
            mode: Mode::Accuracy,
            punctuation: wants(Goal::Punctuation),
            capitals: wants(Goal::Punctuation),
            no_backspace: wants(Goal::LessBackspace),
            pace: wants(Goal::Consistency),
            min_accuracy: s.target_accuracy,
            ..base.clone()
        },
    ));
    if wants(Goal::Endurance) {
        let long =
            TestConfig { mode: Mode::Endurance, content: Content::Paragraphs, ..base.clone() };
        parts.push((speed, "Endurance", StepKind::Plain, long));
    } else {
        let pace = TestConfig { mode: Mode::Speed, pace: true, ..base.clone() };
        parts.push((speed, "Controlled speed", StepKind::Plain, pace));
    }
    parts.push((
        1,
        "Final assessment",
        StepKind::Plain,
        TestConfig { mode: Mode::Assessment, ..base },
    ));

    let weight: u32 = parts.iter().map(|p| p.0).sum();
    let total = minutes * 60;
    let mut left = total;
    let last = parts.len() - 1;
    let steps = parts
        .into_iter()
        .enumerate()
        .map(|(i, (w, name, kind, config))| {
            // Round to five seconds and give the remainder to the last step.
            let share = (total * w / weight) / 5 * 5;
            let seconds = if i == last { left } else { share };
            left -= seconds;
            let config = TestConfig { limit: Limit::Seconds(seconds), ..config };
            Step { name: name.into(), kind, config, done: false }
        })
        .collect();
    Plan { day: day.into(), minutes, steps }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recommendation {
    pub config: TestConfig,
    pub reason: String,
}

/// The single most useful next exercise. Accuracy comes before speed.
pub fn recommend(
    sessions: &[Summary],
    ranking: &Ranking,
    level: u8,
    target_accuracy: u8,
    language: Language,
) -> Recommendation {
    let base = TestConfig { language, difficulty: level, ..Default::default() };
    let ranked: Vec<&Summary> = sessions.iter().filter(|s| s.ranked).take(5).collect();
    let of = |f: fn(&Summary) -> Option<f64>| {
        mean(&ranked.iter().filter_map(|s| f(s)).collect::<Vec<_>>())
    };
    let Some(accuracy) = of(|s| Some(s.accuracy)) else {
        return Recommendation {
            config: TestConfig { mode: Mode::Assessment, ..base },
            reason: "A one-minute assessment sets your baseline.".into(),
        };
    };
    let target = f64::from(target_accuracy);
    if accuracy < target - 2.0 {
        return Recommendation {
            config: TestConfig { mode: Mode::Accuracy, min_accuracy: target_accuracy, ..base },
            reason: format!(
                "Recent accuracy is {accuracy:.1}%, below your {target_accuracy}% target. Slow down a little."
            ),
        };
    }
    let weak: Vec<&str> = ranking
        .weak_chars()
        .take(2)
        .chain(ranking.weak_combinations().take(2))
        .map(|a| a.token.as_str())
        .collect();
    if !weak.is_empty() {
        return Recommendation {
            config: adaptive::config_for(level, language, target),
            reason: format!("Targets your weakest spots: {}.", weak.join(", ")),
        };
    }
    if let Some(c) = of(|s| s.consistency).filter(|c| *c < 70.0) {
        return Recommendation {
            config: TestConfig { mode: Mode::Practice, pace: true, ..base },
            reason: format!("Consistency is {c:.0}%. Follow the pace marker for an even rhythm."),
        };
    }
    Recommendation {
        config: TestConfig { mode: Mode::Burst, limit: Limit::Seconds(15), ..base },
        reason: "Accuracy is on target and nothing stands out as weak, so work on peak speed."
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn situation() -> Situation {
        Situation {
            wpm: Some(60.0),
            level: 3,
            weak_keys: true,
            weak_combinations: true,
            goals: vec![],
            language: Language::English,
            target_accuracy: 97,
        }
    }

    #[test]
    fn fifteen_minutes_match_the_reference_plan() {
        let p = plan("2027-01-01", 15, &situation());
        let minutes: Vec<u32> = p.steps.iter().map(|s| s.seconds() / 60).collect();
        assert_eq!(minutes, [2, 4, 3, 3, 2, 1]);
        assert_eq!(p.steps[1].kind, StepKind::WeakKeys);
    }

    #[test]
    fn recommendations_put_accuracy_first() {
        use crate::training::adaptive::tests::summary;
        let next = |sessions: &[Summary]| {
            recommend(sessions, &Ranking::default(), 3, 97, Language::English).config.mode
        };
        assert_eq!(next(&[]), Mode::Assessment);
        assert_eq!(next(&vec![summary(Mode::Test, 90.0, 1); 5]), Mode::Accuracy);
        assert_eq!(next(&vec![summary(Mode::Test, 98.0, 1); 5]), Mode::Burst);
        let mut uneven = summary(Mode::Test, 98.0, 1);
        uneven.consistency = Some(50.0);
        assert_eq!(next(&vec![uneven; 5]), Mode::Practice);
    }

    #[test]
    fn plans_always_fill_the_time() {
        for minutes in [1, 5, 7, 10, 20, 30, 90] {
            for goals in [vec![], Goal::ALL.to_vec()] {
                let p = plan("d", minutes, &Situation { goals, ..situation() });
                assert_eq!(p.steps.iter().map(Step::seconds).sum::<u32>(), minutes * 60);
                assert!(p.steps.iter().all(|s| s.seconds() >= 3));
            }
        }
    }

    #[test]
    fn the_plan_follows_the_typist() {
        let p =
            plan("d", 15, &Situation { weak_keys: false, weak_combinations: false, ..situation() });
        assert!(p.steps.iter().all(|s| s.kind == StepKind::Plain));
        let slow = plan("d", 15, &situation()).steps[0].seconds();
        let fast = plan("d", 15, &Situation { wpm: Some(130.0), ..situation() }).steps[0].seconds();
        assert!(fast < slow);
        let p = plan("d", 15, &Situation { goals: vec![Goal::LessBackspace], ..situation() });
        assert!(p.steps[3].config.no_backspace);
    }
}
