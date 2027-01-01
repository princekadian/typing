//! Milestones computed from recorded sessions. Speed milestones also demand accuracy.

use crate::analytics::stats::Totals;
use crate::core::metrics::mean;
use crate::db::repository::Activity;
use crate::progress::longest_streak;
use crate::session::Summary;

pub struct Achievement {
    pub id: &'static str,
    pub title: &'static str,
    pub requirement: &'static str,
}

const fn a(id: &'static str, title: &'static str, requirement: &'static str) -> Achievement {
    Achievement { id, title, requirement }
}

pub const ALL: [Achievement; 16] = [
    a("wpm_40", "40 WPM", "Type 40 WPM for 30 seconds with at least 95% accuracy"),
    a("wpm_60", "60 WPM", "Type 60 WPM for 30 seconds with at least 95% accuracy"),
    a("wpm_80", "80 WPM", "Type 80 WPM for 30 seconds with at least 95% accuracy"),
    a("wpm_100", "100 WPM", "Type 100 WPM for 30 seconds with at least 95% accuracy"),
    a("wpm_130", "130 WPM", "Type 130 WPM for 30 seconds with at least 95% accuracy"),
    a("accuracy_99", "Precise", "Reach 99% accuracy over at least 200 keystrokes"),
    a("accuracy_100", "Flawless", "Type at least 300 keystrokes without a single error"),
    a("streak_7", "One week", "Practise at least a minute a day for 7 days in a row"),
    a("streak_30", "One month", "Practise at least a minute a day for 30 days in a row"),
    a("time_1h", "First hour", "Practise for a total of 1 hour"),
    a("time_10h", "Ten hours", "Practise for a total of 10 hours"),
    a("time_50h", "Fifty hours", "Practise for a total of 50 hours"),
    a("weak_key", "Weakness solved", "Halve the error rate of a key you used to mistype often"),
    a(
        "fewer_errors",
        "Cleaner typing",
        "Halve your average error rate compared with your first 10 sessions",
    ),
    a(
        "steady",
        "Steady hands",
        "Finish 10 sessions in a row with 95% accuracy and 75% consistency",
    ),
    a(
        "endurance",
        "Long distance",
        "Type for 10 minutes in one session with at least 95% accuracy",
    ),
];

/// Identifiers of everything the history has earned. `sessions` is newest first.
pub fn earned(sessions: &[Summary], activity: &[Activity], totals: &Totals) -> Vec<&'static str> {
    let ranked: Vec<&Summary> = sessions.iter().filter(|s| s.ranked).collect();
    let best = ranked
        .iter()
        .filter(|s| s.duration_s >= 30.0 && s.accuracy >= 95.0)
        .map(|s| s.wpm)
        .fold(0.0, f64::max);
    let hours = activity.iter().map(|a| a.seconds).sum::<f64>() / 3600.0;
    let streak = longest_streak(activity);

    let weak_key = totals.chars.values().any(|a| {
        let life = a.errors() / a.attempts.max(1.0);
        let recent = a.recent_errors / a.recent_attempts.max(1.0);
        a.attempts >= 200.0 && life >= 0.06 && recent <= life / 2.0
    });
    let error_rate = |v: &[&Summary]| {
        mean(&v.iter().map(|s| 100.0 - s.accuracy).collect::<Vec<_>>()).unwrap_or(0.0)
    };
    let fewer_errors = ranked.len() >= 30 && {
        let first = error_rate(&ranked[ranked.len() - 10..]);
        first >= 3.0 && error_rate(&ranked[..10]) <= first / 2.0
    };
    let steady = ranked.windows(10).any(|w| {
        w.iter().all(|s| {
            s.duration_s >= 30.0 && s.accuracy >= 95.0 && s.consistency.is_some_and(|c| c >= 75.0)
        })
    });

    ALL.iter()
        .map(|a| a.id)
        .filter(|id| match *id {
            "wpm_40" => best >= 40.0,
            "wpm_60" => best >= 60.0,
            "wpm_80" => best >= 80.0,
            "wpm_100" => best >= 100.0,
            "wpm_130" => best >= 130.0,
            "accuracy_99" => ranked.iter().any(|s| s.attempts >= 200 && s.accuracy >= 99.0),
            "accuracy_100" => ranked.iter().any(|s| s.attempts >= 300 && s.errors == 0),
            "streak_7" => streak >= 7,
            "streak_30" => streak >= 30,
            "time_1h" => hours >= 1.0,
            "time_10h" => hours >= 10.0,
            "time_50h" => hours >= 50.0,
            "weak_key" => weak_key,
            "fewer_errors" => fewer_errors,
            "steady" => steady,
            "endurance" => ranked.iter().any(|s| s.duration_s >= 600.0 && s.accuracy >= 95.0),
            _ => false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Mode;
    use crate::training::adaptive::tests::summary;

    fn with(f: impl Fn(&mut Summary)) -> Vec<&'static str> {
        let mut s = summary(Mode::Test, 97.0, 1);
        f(&mut s);
        earned(&[s], &[], &Totals::default())
    }

    #[test]
    fn speed_needs_accuracy_and_length() {
        assert!(with(|s| s.wpm = 101.0).contains(&"wpm_100"));
        assert!(
            !with(|s| {
                s.wpm = 101.0;
                s.accuracy = 90.0
            })
            .contains(&"wpm_100")
        );
        assert!(
            !with(|s| {
                s.wpm = 101.0;
                s.duration_s = 15.0
            })
            .contains(&"wpm_100")
        );
        assert!(
            with(|s| {
                s.wpm = 101.0;
                s.ranked = false
            })
            .is_empty()
        );
    }

    #[test]
    fn steadiness_needs_ten_sessions() {
        let s = summary(Mode::Test, 97.0, 1);
        assert!(!earned(&vec![s.clone(); 9], &[], &Totals::default()).contains(&"steady"));
        assert!(earned(&vec![s; 10], &[], &Totals::default()).contains(&"steady"));
    }

    #[test]
    fn nothing_is_earned_without_data() {
        assert!(earned(&[], &[], &Totals::default()).is_empty());
        let mut ids: Vec<_> = ALL.iter().map(|a| a.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ALL.len());
    }
}
