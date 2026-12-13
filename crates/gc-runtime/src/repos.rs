//! Which project an agent works in.
//!
//! A project is the repository a working folder sits in, so two agents in
//! one repository, or one in a worktree of it, show as the same project. A
//! folder outside any repository is its own project. What is found here goes
//! into the log as an app record, like every other fact; nothing but a name
//! and a path is read, and a remote's address is never kept.

use gc_core::Office;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How many project colours the surfaces have.
pub const COLORS: u32 = 8;
/// The colours a new project may be given without being asked. The rest,
/// dark purple and the theme blue, are only worn when the person picks them.
const AUTO_COLORS: u32 = 6;

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub root: String,
    pub name: String,
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// The main folder of the repository a worktree belongs to, read from the
/// worktree's `.git` file.
fn main_repo_of_worktree(git_file: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(git_file).ok()?;
    let git_dir = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?.trim();
    let (main, _) = git_dir.split_once("/.git/worktrees/")?;
    Some(PathBuf::from(main))
}

/// The top folder of the repository `cwd` is in, or `cwd` itself when it is
/// not in one. The home folder is never taken as the repository of a folder
/// inside it, so a dotfiles repository does not swallow everything.
fn root_of(cwd: &Path, home: &Path) -> PathBuf {
    for dir in cwd.ancestors() {
        if dir != cwd && dir == home {
            break;
        }
        let git = dir.join(".git");
        if git.is_dir() {
            return dir.to_path_buf();
        }
        if git.is_file() {
            return main_repo_of_worktree(&git).unwrap_or_else(|| dir.to_path_buf());
        }
    }
    cwd.to_path_buf()
}

/// The repository's name on its `origin` remote, from `.git/config`. Only
/// the last part of the address is taken.
fn remote_name(root: &Path) -> Option<String> {
    let config = fs::read_to_string(root.join(".git").join("config")).ok()?;
    let mut in_origin = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_origin = line.replace(' ', "") == "[remote\"origin\"]";
        } else if in_origin {
            if let Some((key, url)) = line.split_once('=') {
                if key.trim() == "url" {
                    let url = url.trim().trim_end_matches('/');
                    let last = url.rsplit(['/', ':']).next().unwrap_or("");
                    let name = last.strip_suffix(".git").unwrap_or(last);
                    return Some(name.to_string()).filter(|n| !n.is_empty());
                }
            }
        }
    }
    None
}

/// A name a person would recognise: dashes and underscores read as spaces.
fn readable(name: &str) -> String {
    name.replace(['-', '_'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find_in(cwd: &str, home: &Path) -> Found {
    let trimmed = cwd.trim_end_matches('/');
    let cwd = Path::new(if trimmed.is_empty() { "/" } else { trimmed });
    let root = root_of(cwd, home);
    let name = if root == home {
        "Home folder".to_string()
    } else {
        let folder = root.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let name = readable(&remote_name(&root).unwrap_or(folder));
        if name.is_empty() { root.to_string_lossy().into_owned() } else { name }
    };
    Found { root: root.to_string_lossy().into_owned(), name }
}

/// The project a working folder belongs to.
pub fn find(cwd: &str) -> Found {
    find_in(cwd, &home())
}

/// The colour for a new project: the one fewest projects on the floor are
/// wearing, so the projects in front of the person look different. A colour
/// the person picked for a project is left for that project, even while it
/// has no agents, as long as another colour is free.
fn pick_color(office: &Office, also_taken: &[u32]) -> u32 {
    let mut worn = vec![0usize; COLORS as usize];
    let seated: HashSet<&str> = office.desks.values().filter_map(|a| office.repo_of(&a.cwd)).map(|r| r.root.as_str()).collect();
    for repo in office.repos.iter().filter(|r| seated.contains(r.root.as_str())) {
        worn[(repo.color % COLORS) as usize] += 1;
    }
    for color in also_taken {
        worn[(color % COLORS) as usize] += 1;
    }
    let kept: HashSet<u32> = office.repos.iter().filter(|r| r.color_chosen).map(|r| r.color % COLORS).collect();
    let free: Vec<u32> = (0..AUTO_COLORS).filter(|c| !kept.contains(c)).collect();
    let pool = if free.is_empty() { (0..AUTO_COLORS).collect() } else { free };
    pool.into_iter().min_by_key(|c| worn[*c as usize]).unwrap_or(0)
}

/// How long to wait before looking again at a folder the Mac would not let
/// the app read.
const RETRY_BLOCKED: Duration = Duration::from_secs(30);

/// Records the project of each agent's folder, once per folder.
#[derive(Default)]
pub struct Recorder {
    /// Folders already recorded, so one is written once even before its
    /// record has come back through the log.
    done: HashSet<String>,
    /// Folders the app was not allowed to read, and when it last tried. A
    /// guess made without looking would be kept for good, so these wait
    /// until the person has allowed access.
    blocked: HashMap<String, Instant>,
}

impl Recorder {
    /// Looks up the project of every agent whose folder is new, and records it.
    pub fn record_new(&mut self, home_dir: &Path, office: &Office) {
        let mut taken: Vec<u32> = Vec::new();
        let mut new_roots: Vec<(String, u32)> = Vec::new();
        for agent in office.desks.values() {
            let cwd = &agent.cwd;
            if cwd.is_empty() || office.folders.contains_key(cwd) || self.done.contains(cwd) {
                continue;
            }
            if self.blocked.get(cwd).is_some_and(|tried| tried.elapsed() < RETRY_BLOCKED) {
                continue;
            }
            if fs::read_dir(cwd).is_err_and(|e| e.kind() == ErrorKind::PermissionDenied) {
                self.blocked.insert(cwd.clone(), Instant::now());
                continue;
            }
            self.blocked.remove(cwd);
            let found = find(cwd);
            let known = office.repos.iter().find(|r| r.root == found.root).map(|r| r.color);
            let color = known.or_else(|| new_roots.iter().find(|(root, _)| *root == found.root).map(|(_, c)| *c)).unwrap_or_else(|| {
                let color = pick_color(office, &taken);
                taken.push(color);
                new_roots.push((found.root.clone(), color));
                color
            });
            let action = json!({ "kind": "repo", "cwd": cwd, "root": found.root, "name": found.name, "color": color });
            if crate::append_app_event(home_dir, action).is_ok() {
                self.done.insert(cwd.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gc-repos-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_subfolder_and_a_worktree_belong_to_their_repository() {
        let home = scratch("tree");
        let repo = home.join("code/web-app");
        fs::create_dir_all(repo.join(".git/worktrees/fix")).unwrap();
        fs::create_dir_all(repo.join("src/pages")).unwrap();
        fs::write(
            repo.join(".git/config"),
            "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = git@example.com:acme/Storefront-Web.git\n\tfetch = +refs/heads/*\n",
        )
        .unwrap();
        let worktree = home.join("trees/fix");
        fs::create_dir_all(&worktree).unwrap();
        fs::write(worktree.join(".git"), format!("gitdir: {}/.git/worktrees/fix\n", repo.display())).unwrap();

        let root = repo.to_string_lossy().into_owned();
        let expected = Found { root: root.clone(), name: "Storefront Web".to_string() };
        assert_eq!(find_in(&root, &home), expected);
        assert_eq!(find_in(&format!("{root}/src/pages/"), &home), expected);
        assert_eq!(find_in(&worktree.to_string_lossy(), &home), expected);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_folder_outside_any_repository_is_its_own_project() {
        let home = scratch("plain");
        // The home folder is a repository here; a folder inside is not part of it.
        fs::create_dir_all(home.join(".git")).unwrap();
        let notes = home.join("monthly_notes");
        fs::create_dir_all(&notes).unwrap();
        let found = find_in(&notes.to_string_lossy(), &home);
        assert_eq!(found, Found { root: notes.to_string_lossy().into_owned(), name: "monthly notes".to_string() });
        assert_eq!(find_in(&home.to_string_lossy(), &home).name, "Home folder");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_new_project_never_takes_a_colour_the_person_picked() {
        let line = |app: serde_json::Value| gc_core::Record::parse(&json!({ "ts": 1.0, "app": app }).to_string()).unwrap();
        // One project, with no agent at a desk, whose colour was picked by hand.
        let office = Office::from_records(&[
            line(json!({ "kind": "repo", "cwd": "/code/web", "root": "/code/web", "name": "web", "color": 3 })),
            line(json!({ "kind": "color_repo", "root": "/code/web", "color": 0 })),
        ]);
        assert_eq!(pick_color(&office, &[]), 1, "green is kept, so the next free colour is used");
        assert_eq!(pick_color(&office, &[1, 2]), 3);
    }

    #[test]
    fn a_remote_address_gives_only_its_last_part() {
        let home = scratch("remote");
        let repo = home.join("r");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::write(repo.join(".git/config"), "[remote \"upstream\"]\n\turl = https://example.com/other/Wrong.git\n[remote \"origin\"]\n\turl = https://user:secret@example.com/acme/billing_api/\n").unwrap();
        assert_eq!(remote_name(&repo).as_deref(), Some("billing_api"));
        assert_eq!(find_in(&repo.to_string_lossy(), &home).name, "billing api");
        let _ = fs::remove_dir_all(&home);
    }
}
