//! Recurring tasks: work that comes round on a schedule, such as monthly
//! invoices or a stakeholder update.
//!
//! A recurring task is a saved task with a schedule. It hangs on the
//! calendar until it comes due. Running it starts an ordinary agent, which
//! takes a desk like any other. This module only knows dates; it never
//! starts anything by itself.

use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Schedule {
    /// Every week. `weekday` counts from Monday as 0.
    Weekly { weekday: u32 },
    /// Every month on a day of the month. A day past the end of a short
    /// month means its last day.
    Monthly { day: u32 },
    /// Every month on, say, the first Monday. `week` is 1 to 4.
    MonthlyWeekday { week: u32, weekday: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub name: String,
    /// The project folder the agent works in.
    pub cwd: String,
    /// What the agent is asked to do each time.
    pub prompt: String,
    pub schedule: Schedule,
    pub created: f64,
    #[serde(default)]
    pub last_run: Option<f64>,
}

const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const ORDINALS: [&str; 4] = ["First", "Second", "Third", "Fourth"];

fn ordinal(day: u32) -> String {
    let suffix = match (day % 10, day % 100) {
        (1, 11) | (2, 12) | (3, 13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{day}{suffix}")
}

pub fn describe(schedule: &Schedule) -> String {
    match schedule {
        Schedule::Weekly { weekday } => format!("Every {}", WEEKDAYS[(*weekday % 7) as usize]),
        Schedule::Monthly { day } if *day >= 29 => format!("Every month on the {} or the last day", ordinal(*day)),
        Schedule::Monthly { day } => format!("Every month on the {}", ordinal(*day)),
        Schedule::MonthlyWeekday { week, weekday } => format!(
            "{} {} of the month",
            ORDINALS[(week.clamp(&1, &4) - 1) as usize],
            WEEKDAYS[(*weekday % 7) as usize]
        ),
    }
}

fn days_in_month(date: NaiveDate) -> u32 {
    let (year, month) = if date.month() == 12 { (date.year() + 1, 1) } else { (date.year(), date.month() + 1) };
    NaiveDate::from_ymd_opt(year, month, 1).map(|first| (first - Duration::days(1)).day()).unwrap_or(28)
}

fn falls_on(schedule: &Schedule, date: NaiveDate) -> bool {
    let weekday = date.weekday().num_days_from_monday();
    match schedule {
        Schedule::Weekly { weekday: w } => weekday == w % 7,
        Schedule::Monthly { day } => date.day() == (*day).clamp(1, days_in_month(date)),
        Schedule::MonthlyWeekday { week, weekday: w } => weekday == w % 7 && (date.day() - 1) / 7 + 1 == (*week).clamp(1, 4),
    }
}

/// The latest scheduled date on or before `date`.
pub fn last_occurrence(schedule: &Schedule, date: NaiveDate) -> Option<NaiveDate> {
    (0..70).map(|back| date - Duration::days(back)).find(|d| falls_on(schedule, *d))
}

/// The first scheduled date after `date`.
pub fn next_occurrence(schedule: &Schedule, date: NaiveDate) -> Option<NaiveDate> {
    (1..70).map(|ahead| date + Duration::days(ahead)).find(|d| falls_on(schedule, *d))
}

fn local_date(ts: f64) -> NaiveDate {
    Local.timestamp_opt(ts as i64, 0).single().map(|t| t.date_naive()).unwrap_or_default()
}

fn short(date: NaiveDate) -> String {
    format!("{} {}", date.day(), MONTHS[date.month0() as usize])
}

/// How a task stands today: when it is next due, and whether it is waiting
/// to be run. Pure, so the calendar can be tested with fixed dates.
pub fn view(task: &Task, today: NaiveDate) -> Value {
    let created = local_date(task.created);
    let ran = task.last_run.map(local_date);
    let latest = last_occurrence(&task.schedule, today).filter(|d| *d >= created);
    let owed = latest.filter(|d| ran.map_or(true, |r| r < *d));
    let next = next_occurrence(&task.schedule, today);

    let (state, shown, detail) = match (owed, ran) {
        (Some(due), _) if due == today => ("due", Some(due), "Due today".to_string()),
        (Some(due), _) => ("missed", Some(due), format!("Missed on {}. It waits for you instead of running late.", short(due))),
        (None, Some(r)) if r == today => ("ran_today", next, "Started today.".to_string()),
        (None, _) => {
            let days = next.map(|n| (n - today).num_days()).unwrap_or(0);
            let when = match days {
                1 => "tomorrow".to_string(),
                n => format!("in {n} days"),
            };
            ("upcoming", next, format!("Next run {when}."))
        }
    };
    let project = task.cwd.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
    json!({
        "id": task.id,
        "name": task.name,
        "cwd": task.cwd,
        "project": project,
        "schedule": describe(&task.schedule),
        "state": state,
        "detail": detail,
        "month": shown.map(|d| MONTHS[d.month0() as usize]),
        "day": shown.map(|d| d.day()),
        "last_run": task.last_run,
    })
}

pub fn views(tasks: &[Task], now: f64) -> Vec<Value> {
    let today = local_date(now);
    let mut all: Vec<Value> = tasks.iter().map(|t| view(t, today)).collect();
    // Tasks that are waiting on the person come first.
    all.sort_by_key(|v| match v["state"].as_str() {
        Some("missed") => 0,
        Some("due") => 1,
        Some("ran_today") => 2,
        _ => 3,
    });
    all
}

fn file(home: &Path) -> std::path::PathBuf {
    home.join("recurring.json")
}

pub fn load(home: &Path) -> Vec<Task> {
    std::fs::read_to_string(file(home)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

pub fn save(home: &Path, tasks: &[Task]) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?;
    let text = serde_json::to_string_pretty(tasks).unwrap_or_else(|_| "[]".to_string());
    std::fs::write(file(home), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn at_noon(d: NaiveDate) -> f64 {
        Local.from_local_datetime(&d.and_hms_opt(12, 0, 0).unwrap()).single().unwrap().timestamp() as f64
    }

    fn task(schedule: Schedule, created: NaiveDate, last_run: Option<NaiveDate>) -> Task {
        Task {
            id: "t1".into(),
            name: "Invoices and invoice emails".into(),
            cwd: "/code/books".into(),
            prompt: "Produce this month's invoices and draft the emails. Do not send anything.".into(),
            schedule,
            created: at_noon(created),
            last_run: last_run.map(at_noon),
        }
    }

    #[test]
    fn schedules_read_the_way_a_person_would_say_them() {
        assert_eq!(describe(&Schedule::Monthly { day: 1 }), "Every month on the 1st");
        assert_eq!(describe(&Schedule::Monthly { day: 22 }), "Every month on the 22nd");
        assert_eq!(describe(&Schedule::Weekly { weekday: 4 }), "Every Friday");
        assert_eq!(describe(&Schedule::MonthlyWeekday { week: 1, weekday: 0 }), "First Monday of the month");
    }

    #[test]
    fn the_first_monday_of_january_2027_is_the_fourth() {
        let schedule = Schedule::MonthlyWeekday { week: 1, weekday: 0 };
        assert_eq!(next_occurrence(&schedule, date(2026, 12, 13)), Some(date(2027, 1, 4)));
        assert_eq!(last_occurrence(&schedule, date(2026, 12, 13)), Some(date(2026, 12, 7)));
    }

    #[test]
    fn a_day_past_the_end_of_the_month_means_its_last_day() {
        let schedule = Schedule::Monthly { day: 31 };
        assert_eq!(next_occurrence(&schedule, date(2027, 2, 1)), Some(date(2027, 2, 28)));
        assert_eq!(next_occurrence(&schedule, date(2027, 2, 28)), Some(date(2027, 3, 31)));
    }

    #[test]
    fn a_task_is_due_on_its_day_until_it_is_run() {
        let monthly = Schedule::Monthly { day: 1 };
        let due = view(&task(monthly.clone(), date(2026, 12, 13), None), date(2027, 1, 1));
        assert_eq!((due["state"].as_str(), due["detail"].as_str()), (Some("due"), Some("Due today")));
        assert_eq!((due["month"].as_str(), due["day"].as_u64()), (Some("Jan"), Some(1)));

        let ran = view(&task(monthly, date(2026, 12, 13), Some(date(2027, 1, 1))), date(2027, 1, 1));
        assert_eq!(ran["state"], "ran_today");
        assert_eq!((ran["month"].as_str(), ran["day"].as_u64()), (Some("Feb"), Some(1)), "the card turns to the next date");
    }

    #[test]
    fn a_missed_run_waits_for_the_person() {
        let v = view(&task(Schedule::Monthly { day: 1 }, date(2026, 12, 13), None), date(2027, 1, 3));
        assert_eq!(v["state"], "missed");
        assert_eq!(v["detail"], "Missed on 1 Jan. It waits for you instead of running late.");
    }

    #[test]
    fn a_new_task_is_not_owed_for_dates_before_it_existed() {
        let v = view(&task(Schedule::Monthly { day: 1 }, date(2026, 12, 13), None), date(2026, 12, 13));
        assert_eq!(v["state"], "upcoming");
        assert_eq!(v["detail"], "Next run in 19 days.");
        assert_eq!((v["month"].as_str(), v["day"].as_u64()), (Some("Jan"), Some(1)));
    }
}
