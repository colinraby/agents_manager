//! Jira, read-only: which projects exist and what state a ticket is in.
//!
//! Ground Control never writes to Jira. A ticket's status only adds a mark
//! to an agent; it never closes one.

use crate::Settings;
use gc_core::Ticket;
use serde_json::Value;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub struct Jira {
    site: String,
    email: String,
    token: String,
}

/// Looks like `DEV-12`. Anything else is never sent to Jira.
pub fn is_ticket_key(key: &str) -> bool {
    let Some((prefix, number)) = key.split_once('-') else { return false };
    (2..=10).contains(&prefix.len())
        && prefix.starts_with(|c: char| c.is_ascii_uppercase())
        && prefix.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && (1..=7).contains(&number.len())
        && number.chars().all(|c| c.is_ascii_digit())
}

/// The Atlassian email and API token. Taken from the environment, or from
/// the `env` block of the person's Claude Code settings, where they already
/// keep them and have agreed to their reuse here.
fn credentials() -> Option<(String, String)> {
    let from_env = |key: &str| std::env::var(key).ok().filter(|v| !v.is_empty());
    if let (Some(email), Some(token)) = (from_env("ATLASSIAN_EMAIL"), from_env("ATLASSIAN_API_TOKEN")) {
        return Some((email, token));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let text = std::fs::read_to_string(home.join(".claude").join("settings.json")).ok()?;
    let settings: Value = serde_json::from_str(&text).ok()?;
    let env = settings.get("env")?;
    let read = |key: &str| env.get(key).and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_string);
    Some((read("ATLASSIAN_EMAIL")?, read("ATLASSIAN_API_TOKEN")?))
}

fn quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

impl Jira {
    pub fn from_settings(settings: &Settings) -> Option<Jira> {
        let site = settings.jira_site.as_deref()?.trim().trim_end_matches('/').to_string();
        if !site.starts_with("https://") {
            return None;
        }
        let (email, token) = credentials()?;
        Some(Jira { site, email, token })
    }

    pub fn browse_url(&self, key: &str) -> String {
        format!("{}/browse/{key}", self.site)
    }

    fn get(&self, path: &str) -> Option<Value> {
        // The credentials go to curl on standard input, never on the command
        // line, where other processes could read them.
        let config = format!(
            "user = \"{}:{}\"\nheader = \"Accept: application/json\"\nsilent\nfail\nmax-time = 20\nurl = \"{}{}\"\n",
            quoted(&self.email),
            quoted(&self.token),
            self.site,
            path
        );
        let mut child = Command::new("/usr/bin/curl")
            .args(["-K", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        child.stdin.take()?.write_all(config.as_bytes()).ok()?;
        let output = child.wait_with_output().ok()?;
        if !output.status.success() {
            return None;
        }
        serde_json::from_slice(&output.stdout).ok()
    }

    /// The keys of every project the account can see.
    pub fn projects(&self) -> Option<Vec<String>> {
        let reply = self.get("/rest/api/3/project/search?maxResults=200")?;
        let mut keys: Vec<String> = reply
            .get("values")?
            .as_array()?
            .iter()
            .filter_map(|p| p.get("key").and_then(Value::as_str).map(str::to_string))
            .collect();
        keys.sort();
        Some(keys)
    }

    pub fn ticket(&self, key: &str) -> Option<Ticket> {
        if !is_ticket_key(key) {
            return None;
        }
        let reply = self.get(&format!("/rest/api/3/issue/{key}?fields=summary,status"))?;
        let fields = reply.get("fields")?;
        let status = fields.get("status")?;
        let text = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or("").to_string();
        Some(Ticket {
            summary: text(fields.get("summary")),
            status: text(status.get("name")),
            category: text(status.get("statusCategory").and_then(|c| c.get("key"))),
        })
    }
}

/// The git branch checked out in a folder, if it is a repository.
pub fn branch_of(cwd: &str) -> Option<String> {
    if cwd.is_empty() {
        return None;
    }
    let output = Command::new("/usr/bin/git")
        .args(["-C", cwd, "rev-parse", "--abbrev-ref", "HEAD"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let branch = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (output.status.success() && !branch.is_empty() && branch != "HEAD").then_some(branch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_well_formed_keys_reach_jira() {
        assert!(is_ticket_key("DEV-12"));
        assert!(is_ticket_key("APP2-1044"));
        for bad in ["dev-12", "DEV12", "DEV-", "E-1", "DEV-12/../../x", "DEV-1?fields=*", ""] {
            assert!(!is_ticket_key(bad), "{bad} must be rejected");
        }
    }

    #[test]
    fn quotes_cannot_break_out_of_the_curl_config() {
        assert_eq!(quoted("a\"b\\c"), "a\\\"b\\\\c");
    }
}
