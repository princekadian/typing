//! Everything the interface shows about a profile, loaded in one go on the database thread.

use crate::achievements;
use crate::analytics::stats::Totals;
use crate::analytics::weakness::WeaknessParams;
use crate::db::repository::{Activity, Exercise, Profile, Record, Repository};
use crate::db::{Result, local_day, unix_now};
use crate::progress::{self, Averages};
use crate::session::Summary;
use crate::training::adaptive::Ranking;
use crate::training::planner::Plan;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub profile: i64,
    pub profiles: Vec<Profile>,
    /// Newest first.
    pub sessions: Vec<Summary>,
    pub totals: Totals,
    pub ranking: Ranking,
    pub records: Vec<Record>,
    pub activity: Vec<Activity>,
    pub exercises: Vec<Exercise>,
    pub plan: Option<Plan>,
    pub achievements: Vec<(String, i64)>,
    pub windows: Vec<(&'static str, Option<Averages>)>,
    pub improvement: Option<(f64, f64)>,
    pub streak: u32,
    pub today: String,
    pub today_seconds: f64,
    pub total_seconds: f64,
}

impl Snapshot {
    /// Loads a profile and records newly earned achievements. Falls back to the first profile
    /// when the requested one does not exist. Returns the titles that were just earned.
    pub fn load(
        repo: &Repository,
        profile: i64,
        params: &WeaknessParams,
    ) -> Result<(Self, Vec<&'static str>)> {
        let profiles = repo.profiles()?;
        let profile = profiles
            .iter()
            .find(|p| p.id == profile)
            .or_else(|| profiles.first())
            .map_or(profile, |p| p.id);
        let now = unix_now();
        let today = local_day(now);
        let sessions = repo.sessions(profile)?;
        let totals = repo.totals(profile)?;
        let activity = repo.activity(profile)?;

        let had = repo.achievements(profile)?;
        let mut new = Vec::new();
        for id in achievements::earned(&sessions, &activity, &totals) {
            if !had.iter().any(|(h, _)| h == id) {
                repo.unlock(profile, id, now)?;
                new.extend(achievements::ALL.iter().find(|a| a.id == id).map(|a| a.title));
            }
        }

        let snapshot = Self {
            profile,
            profiles,
            ranking: Ranking::new(&totals, params),
            records: repo.records(profile)?,
            exercises: repo.exercises(profile)?,
            plan: repo.plan(profile, &today)?,
            achievements: repo.achievements(profile)?,
            windows: progress::windows(&sessions, now).to_vec(),
            improvement: progress::improvement(&sessions),
            streak: progress::streak(&activity, &today),
            today_seconds: activity.iter().find(|a| a.day == today).map_or(0.0, |a| a.seconds),
            total_seconds: activity.iter().map(|a| a.seconds).sum(),
            today,
            sessions,
            totals,
            activity,
        };
        Ok((snapshot, new))
    }
}
