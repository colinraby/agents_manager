//! Turns raw hook fields into the short lines shown on a card.
//! Everything here is local and instant. Model-written wording is layered on
//! top elsewhere and is never needed for state.

use serde_json::Value;

/// Cuts to `max` characters on a character boundary, with an ellipsis.
pub fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match (chars.next(), chars.clone().next()) {
        // Leave acronyms such as "PR" or "API" alone.
        (Some(first), Some(second)) if second.is_uppercase() => format!("{first}{}", chars.as_str()),
        (Some(first), _) => format!("{}{}", first.to_lowercase(), chars.as_str()),
        _ => String::new(),
    }
}

fn base_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

fn host(url: &str) -> &str {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split('/').next().unwrap_or(rest)
}

/// The live action line: what the agent is doing right now.
pub fn describe_tool(tool: &str, input: Option<&Value>) -> String {
    let field = |key: &str| input.and_then(|i| i.get(key)).and_then(Value::as_str).unwrap_or("");
    match tool {
        "Bash" => {
            let description = field("description");
            if description.is_empty() {
                format!("run {}", clip(field("command"), 60))
            } else {
                clip(&lower_first(description), 80)
            }
        }
        "Read" => format!("read {}", base_name(field("file_path"))),
        "Edit" | "MultiEdit" => format!("edit {}", base_name(field("file_path"))),
        "Write" => format!("write {}", base_name(field("file_path"))),
        "NotebookEdit" => format!("edit {}", base_name(field("notebook_path"))),
        "Grep" => format!("search for {}", clip(field("pattern"), 40)),
        "Glob" => format!("look for {}", clip(field("pattern"), 40)),
        "WebFetch" => format!("fetch {}", host(field("url"))),
        "WebSearch" => format!("search the web for {}", clip(field("query"), 40)),
        "Agent" | "Task" => {
            let description = field("description");
            if description.is_empty() {
                "brief a subagent".to_string()
            } else {
                format!("brief a subagent: {}", clip(&lower_first(description), 50))
            }
        }
        "AskUserQuestion" => "ask you a question".to_string(),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" => "update its task list".to_string(),
        other if other.starts_with("mcp__") => {
            let mut parts = other.splitn(3, "__").skip(1);
            let server = parts.next().unwrap_or("").replace('_', " ");
            let name = parts.next().unwrap_or("").replace('_', " ");
            clip(&format!("use {server}: {name}"), 70)
        }
        other => other.to_lowercase(),
    }
}

/// The exact thing a permission request is about. Always shown as given, so
/// an approval is never based on a paraphrase alone.
pub fn raw_request(tool: &str, input: Option<&Value>) -> String {
    let field = |key: &str| input.and_then(|i| i.get(key)).and_then(Value::as_str).unwrap_or("");
    let detail = match tool {
        "Bash" => field("command").to_string(),
        "Read" | "Edit" | "MultiEdit" | "Write" => field("file_path").to_string(),
        "WebFetch" => field("url").to_string(),
        _ => input.map(|i| i.to_string()).unwrap_or_default(),
    };
    clip(&format!("{tool}: {detail}"), 300)
}

/// A file the tool call touches, if any. Used for the activity digest.
pub fn file_of(tool: &str, input: Option<&Value>) -> Option<String> {
    let key = match tool {
        "Read" | "Edit" | "MultiEdit" | "Write" => "file_path",
        "NotebookEdit" => "notebook_path",
        _ => return None,
    };
    let path = input?.get(key)?.as_str()?;
    Some(base_name(path).to_string())
}

/// A working title from the first prompt, until a better one exists.
pub fn title_from_prompt(prompt: &str) -> Option<String> {
    let line = prompt.lines().map(str::trim).find(|l| !l.is_empty())?;
    // Claude Code also reports turns it starts itself, such as a background
    // task finishing. Those arrive as tagged blocks, not as a person's words.
    if line.starts_with('<') {
        return None;
    }
    let line = line.trim_start_matches(['#', '-', '*', '>', ' ']);
    if line.is_empty() {
        return None;
    }
    let mut title = String::new();
    for word in line.split_whitespace() {
        if !title.is_empty() && title.chars().count() + 1 + word.chars().count() > 60 {
            title.push('…');
            break;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
    }
    Some(clip(&title, 64))
}

pub fn project_of(cwd: &str) -> String {
    base_name(cwd).to_string()
}

fn last_line(text: &str) -> &str {
    text.lines().map(str::trim).rev().find(|l| !l.is_empty()).unwrap_or("")
}

/// The local, instant guess at whether a finished turn is really a question
/// for the person. A model refines this later; a click can always flip it.
pub fn looks_like_question(message: &str) -> bool {
    last_line(message)
        .trim_end_matches(['*', '_', '`', ')', '"', '\'', ' '])
        .ends_with('?')
}

/// The last block of a message: where a closing question lives.
pub fn last_paragraph(message: &str) -> String {
    let block = message
        .rsplit("\n\n")
        .map(str::trim)
        .find(|b| !b.is_empty())
        .unwrap_or("");
    clip(&block.replace('\n', " "), 280)
}

/// The first block of a message: usually the outcome.
pub fn first_paragraph(message: &str) -> String {
    let block = message
        .split("\n\n")
        .map(str::trim)
        .find(|b| !b.is_empty())
        .unwrap_or("");
    clip(&block.replace('\n', " "), 220)
}

/// Things shaped like a ticket key that are not tickets.
const NOT_TICKETS: [&str; 22] = [
    "UTF", "SHA", "ISO", "RFC", "COVID", "GPT", "HTTP", "TLS", "AES", "MD", "IPV", "CVE", "ES",
    "PEP", "WCAG", "RS", "HS", "UTC", "GMT", "MP", "H", "X",
];

/// Jira-style keys (`APP-231`) mentioned in a prompt or a branch name.
/// A cheap first pass; real project keys from Jira confirm them later.
pub fn find_tickets(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut found: Vec<String> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let starts_word = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if !(bytes[i].is_ascii_uppercase() && starts_word) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < bytes.len() && (bytes[j].is_ascii_uppercase() || bytes[j].is_ascii_digit()) {
            j += 1;
        }
        let prefix_len = j - i;
        if (2..=10).contains(&prefix_len) && j < bytes.len() && bytes[j] == b'-' {
            let mut k = j + 1;
            while k < bytes.len() && bytes[k].is_ascii_digit() {
                k += 1;
            }
            let digits = k - (j + 1);
            let ends_word = k == bytes.len() || !bytes[k].is_ascii_alphanumeric();
            if (1..=6).contains(&digits) && ends_word && !NOT_TICKETS.contains(&&text[i..j]) {
                let key = text[i..k].to_string();
                if !found.contains(&key) {
                    found.push(key);
                }
                i = k;
                continue;
            }
        }
        i = j.max(i + 1);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn action_lines_read_like_the_design() {
        let bash = json!({"command": "npm test", "description": "Run the onboarding tests"});
        assert_eq!(describe_tool("Bash", Some(&bash)), "run the onboarding tests");
        let edit = json!({"file_path": "/repo/tests/hooks/dispute.test.ts"});
        assert_eq!(describe_tool("Write", Some(&edit)), "write dispute.test.ts");
        let fetch = json!({"url": "https://pptr.dev/guides/pdf"});
        assert_eq!(describe_tool("WebFetch", Some(&fetch)), "fetch pptr.dev");
        assert_eq!(describe_tool("mcp__claude_ai_Gmail__create_draft", None), "use claude ai Gmail: create draft");
    }

    #[test]
    fn acronyms_keep_their_case() {
        let bash = json!({"command": "gh pr view", "description": "PR status check"});
        assert_eq!(describe_tool("Bash", Some(&bash)), "PR status check");
    }

    #[test]
    fn questions_are_spotted_at_the_end_only() {
        assert!(looks_like_question("Both fixes pass.\n\nDo you want the quick patch or the refactor?"));
        assert!(looks_like_question("Which one should I ship?**"));
        assert!(!looks_like_question("Why did it flicker? The loader rendered twice.\n\nIt is fixed now."));
    }

    #[test]
    fn tickets_are_found_and_lookalikes_are_not() {
        assert_eq!(find_tickets("Fix APP-231 and APP-240, see fix/APP-231-export"), vec!["APP-231", "APP-240"]);
        assert!(find_tickets("Encode as UTF-8 with SHA-256 for GPT-4").is_empty());
        assert!(find_tickets("lowercase app-231 is not a key").is_empty());
    }

    #[test]
    fn titles_come_from_the_first_line() {
        assert_eq!(title_from_prompt("\n# Fix onboarding flicker\nmore detail").as_deref(), Some("Fix onboarding flicker"));
        let long = "Compare three PDF export libraries on bundle size and page fidelity then recommend one for the reports page";
        let title = title_from_prompt(long).unwrap();
        assert!(title.chars().count() <= 64 && title.ends_with('…'));
        assert_eq!(title_from_prompt("<task-notification>\n<task-id>abc</task-id>"), None);
    }
}
