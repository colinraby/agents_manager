//! Automations: work that runs by itself somewhere else on this Mac, such as
//! a scheduled script, and reports to the app by writing one small file.
//!
//! The app never starts, stops or configures an automation. It shows what
//! each one last reported: its name, how many things wait on the person, and
//! when it last checked. A report is `automations/<id>.json` in the app's
//! folder:
//!
//! ```json
//! { "name": "Inbox drafts", "to_review": 3, "unit": "drafts",
//!   "checked": 1767225600, "every": 300, "open": "https://example.com/drafts" }
//! ```
//!
//! Only `name` is required. Reports come from other programs, so they are
//! read as untrusted input: a report that is malformed or too large is left
//! out, a field of the wrong kind is dropped, and only web links are kept.

use serde_json::{json, Value};
use std::path::Path;
use std::time::UNIX_EPOCH;

/// More reports than this are not read.
const MAX_REPORTS: usize = 32;
/// A report larger than this is not read.
const MAX_BYTES: u64 = 16 * 1024;
const DAY: f64 = 86_400.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// The file name without `.json`.
    pub id: String,
    pub name: String,
    /// How many things wait on the person. `None` when the automation does
    /// not count anything.
    pub to_review: Option<u32>,
    /// What is counted, such as "drafts".
    pub unit: Option<String>,
    /// When the automation last checked, in seconds since 1970.
    pub checked: f64,
    /// Seconds between checks. With it, the app can tell when a report is late.
    pub every: Option<f64>,
    /// A web page to open for the review.
    pub open: Option<String>,
    pub note: Option<String>,
}

fn is_id(stem: &str) -> bool {
    (1..=64).contains(&stem.len())
        && !stem.starts_with('.')
        && stem.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// One line of plain text, cut to `max` characters. Empty text is nothing.
fn clean(value: Option<&Value>, max: usize) -> Option<String> {
    let text: String = value?.as_str()?.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    Some(text.chars().take(max).collect())
}

/// Only web links are kept, so opening a report can never start a program
/// or open a file.
fn web_link(value: Option<&Value>) -> Option<String> {
    let link = value?.as_str()?.trim();
    let web = link.starts_with("https://") || link.starts_with("http://");
    let plain = link.len() <= 600 && link.chars().all(|c| !c.is_control() && !c.is_whitespace());
    (web && plain).then(|| link.to_string())
}

fn number(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|n| n.is_finite())
}

/// Reads one report. `modified` stands in when the report does not say when
/// it last checked.
pub fn parse(id: &str, text: &str, modified: f64) -> Option<Report> {
    if !is_id(id) {
        return None;
    }
    let value: Value = serde_json::from_str(text).ok()?;
    let fields = value.as_object()?;
    Some(Report {
        id: id.to_string(),
        name: clean(fields.get("name"), 60)?,
        to_review: number(fields.get("to_review")).filter(|n| *n >= 0.0).map(|n| n.min(9999.0) as u32),
        unit: clean(fields.get("unit"), 24),
        checked: number(fields.get("checked")).filter(|n| *n > 0.0).unwrap_or(modified),
        every: number(fields.get("every")).filter(|n| (30.0..=31.0 * DAY).contains(n)),
        open: web_link(fields.get("open")),
        note: clean(fields.get("note"), 140),
    })
}

/// Every readable report in `home/automations`, by file name.
pub fn load(home: &Path) -> Vec<Report> {
    let Ok(entries) = std::fs::read_dir(home.join("automations")) else { return Vec::new() };
    let mut files: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().map_or(false, |ext| ext == "json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .take(MAX_REPORTS)
        .filter_map(|path| {
            let id = path.file_stem()?.to_str()?.to_string();
            let meta = std::fs::metadata(&path).ok()?;
            if !meta.is_file() || meta.len() > MAX_BYTES {
                return None;
            }
            let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
            parse(&id, &std::fs::read_to_string(&path).ok()?, modified)
        })
        .collect()
}

/// True when an automation that says how often it checks has missed about
/// three checks in a row. A Mac that slept through them shows as late too,
/// which is right: the number may be out of date.
pub fn late(report: &Report, now: f64) -> bool {
    report.every.map_or(false, |every| now - report.checked > (every * 3.0).max(every + 120.0))
}

fn count(n: u64, one: &str) -> String {
    if n == 1 {
        format!("Every {one}")
    } else {
        format!("Every {n} {one}s")
    }
}

/// "Every 5 minutes", for the card. The largest unit that divides evenly is
/// used, so an hour and a half reads "Every 90 minutes".
pub fn describe(every: f64) -> String {
    let seconds = every.round().max(1.0) as u64;
    if seconds % 86_400 == 0 {
        count(seconds / 86_400, "day")
    } else if seconds % 3600 == 0 {
        count(seconds / 3600, "hour")
    } else if seconds % 60 == 0 {
        count(seconds / 60, "minute")
    } else {
        count(seconds, "second")
    }
}

pub fn view(report: &Report, now: f64) -> Value {
    json!({
        "id": report.id,
        "name": report.name,
        "to_review": report.to_review,
        "unit": report.unit,
        "checked": report.checked,
        "schedule": report.every.map(describe),
        "late": late(report, now),
        "can_open": report.open.is_some(),
        "note": report.note,
    })
}

/// What the interface draws. Automations with something to review come first.
pub fn views(reports: &[Report], now: f64) -> Vec<Value> {
    let mut sorted: Vec<&Report> = reports.iter().collect();
    sorted.sort_by(|a, b| {
        let waiting = |r: &Report| r.to_review.unwrap_or(0) > 0;
        waiting(b).cmp(&waiting(a)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    sorted.into_iter().map(|r| view(r, now)).collect()
}

/// The page to open for one automation's review, read again at the moment
/// it is asked for.
pub fn link(home: &Path, id: &str) -> Option<String> {
    load(home).into_iter().find(|r| r.id == id)?.open
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gc-automations-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("automations")).unwrap();
        dir
    }

    #[test]
    fn a_report_is_read_with_its_count_and_schedule() {
        let report = parse(
            "inbox-drafts",
            r#"{ "name": "Inbox drafts", "to_review": 3, "unit": "drafts", "checked": 1000, "every": 300,
                 "open": "https://example.com/drafts", "note": "All good." }"#,
            5.0,
        )
        .unwrap();
        assert_eq!(report.name, "Inbox drafts");
        assert_eq!(report.to_review, Some(3));
        assert_eq!(report.unit.as_deref(), Some("drafts"));
        assert_eq!(report.checked, 1000.0);
        assert_eq!(report.open.as_deref(), Some("https://example.com/drafts"));

        let shown = view(&report, 1100.0);
        assert_eq!(shown["schedule"], "Every 5 minutes");
        assert_eq!(shown["late"], false);
        assert_eq!(shown["can_open"], true);
        assert!(shown.get("open").is_none(), "the link itself never reaches the interface");
    }

    #[test]
    fn only_a_name_is_required_and_wrong_fields_are_dropped() {
        let report = parse("backup", r#"{ "name": "  Nightly\n backup ", "to_review": "three", "every": 5, "unit": 7 }"#, 42.0).unwrap();
        assert_eq!(report.name, "Nightly backup");
        assert_eq!(report.to_review, None, "a count that is not a number is no count");
        assert_eq!(report.every, None, "an interval under half a minute is ignored");
        assert_eq!(report.unit, None);
        assert_eq!(report.checked, 42.0, "the file's own time stands in");

        assert!(parse("x", r#"{ "to_review": 3 }"#, 1.0).is_none(), "no name, no card");
        assert!(parse("x", r#"{ "name": "   " }"#, 1.0).is_none());
        assert!(parse("x", "[1, 2]", 1.0).is_none());
        assert!(parse("x", "not json", 1.0).is_none());
        assert!(parse("../x", r#"{ "name": "A" }"#, 1.0).is_none(), "ids are plain file names");
        assert_eq!(parse("x", r#"{ "name": "A", "to_review": -2 }"#, 1.0).unwrap().to_review, None);
        assert_eq!(parse("x", r#"{ "name": "A", "to_review": 123456 }"#, 1.0).unwrap().to_review, Some(9999));
    }

    #[test]
    fn only_web_links_can_be_opened() {
        let open = |link: &str| parse("x", &json!({ "name": "A", "open": link }).to_string(), 1.0).unwrap().open;
        assert!(open("https://example.com/a?b=1#c").is_some());
        assert!(open("http://localhost:8080/").is_some());
        for bad in ["file:///etc/passwd", "/Applications/Some.app", "vscode://run", "javascript:alert(1)", "https://example.com/a b", "-a Calculator", ""] {
            assert!(open(bad).is_none(), "{bad} must not be opened");
        }
    }

    #[test]
    fn a_report_is_late_after_about_three_missed_checks() {
        let mut report = parse("x", r#"{ "name": "A", "checked": 1000, "every": 300 }"#, 1.0).unwrap();
        assert!(!late(&report, 1000.0 + 600.0));
        assert!(late(&report, 1000.0 + 901.0));
        report.every = None;
        assert!(!late(&report, 1000.0 + 1_000_000.0), "without an interval nothing is ever late");

        assert_eq!(describe(45.0), "Every 45 seconds");
        assert_eq!(describe(60.0), "Every minute");
        assert_eq!(describe(3600.0), "Every hour");
        assert_eq!(describe(7200.0), "Every 2 hours");
        assert_eq!(describe(86_400.0), "Every day");
        assert_eq!(describe(7.0 * 86_400.0), "Every 7 days");
        assert_eq!(describe(5400.0), "Every 90 minutes");
    }

    #[test]
    fn reports_are_read_from_the_folder_and_bad_ones_are_left_out() {
        let home = scratch("load");
        let folder = home.join("automations");
        fs::write(folder.join("b-quiet.json"), r#"{ "name": "Quiet one", "to_review": 0 }"#).unwrap();
        fs::write(folder.join("a-busy.json"), r#"{ "name": "Busy one", "to_review": 2, "open": "https://example.com" }"#).unwrap();
        fs::write(folder.join("broken.json"), "{ nope").unwrap();
        fs::write(folder.join("notes.txt"), r#"{ "name": "Not a report" }"#).unwrap();
        fs::write(folder.join("huge.json"), format!(r#"{{ "name": "Big", "note": "{}" }}"#, "x".repeat(20_000))).unwrap();

        let reports = load(&home);
        assert_eq!(reports.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["a-busy", "b-quiet"]);
        assert!(reports[1].checked > 1_000_000_000.0, "the file's own time is used");

        let shown = views(&reports, reports[0].checked);
        assert_eq!(shown[0]["name"], "Busy one", "something to review comes first");
        assert_eq!(link(&home, "a-busy").as_deref(), Some("https://example.com"));
        assert_eq!(link(&home, "b-quiet"), None);
        assert_eq!(link(&home, "missing"), None);

        assert!(load(&scratch("empty").join("nowhere")).is_empty(), "no folder, no reports");
        let _ = fs::remove_dir_all(&home);
    }
}
