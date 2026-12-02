use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct LogEntry {
    pub hash: String,
    pub at: i64,
    pub subject: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, Default)]
pub struct RepoInfo {
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub dirty: u32,
    pub log: Vec<LogEntry>,
    pub pushed: HashSet<String>,
}

const LIMIT: &str = "200";
const FRESH: Duration = Duration::from_secs(10);

fn git(path: &str, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn parse_log(text: &str) -> Vec<LogEntry> {
    let mut out: Vec<LogEntry> = Vec::new();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix('\u{1e}') {
            let mut f = head.split('\u{1f}');
            let hash = f.next().unwrap_or_default().to_string();
            let at = f.next().and_then(|t| t.parse().ok()).unwrap_or(0);
            let subject = f.next().unwrap_or_default().to_string();
            out.push(LogEntry {
                hash,
                at,
                subject,
                added: 0,
                removed: 0,
            });
            continue;
        }
        let mut cols = line.split('\t');
        let (Some(a), Some(d), Some(_)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        if let Some(last) = out.last_mut() {
            last.added += a.parse::<u32>().unwrap_or(0);
            last.removed += d.parse::<u32>().unwrap_or(0);
        }
    }
    out
}

fn read(path: &str) -> Option<RepoInfo> {
    git(path, &["rev-parse", "--is-inside-work-tree"])?;
    let branch = git(path, &["branch", "--show-current"])
        .unwrap_or_default()
        .trim()
        .to_string();
    let upstream = git(path, &["rev-parse", "--abbrev-ref", "@{u}"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let (behind, ahead) = upstream
        .as_ref()
        .and_then(|_| {
            git(
                path,
                &["rev-list", "--left-right", "--count", "@{u}...HEAD"],
            )
        })
        .and_then(|s| {
            let mut it = s.split_whitespace().map(|x| x.parse::<u32>().unwrap_or(0));
            Some((it.next()?, it.next()?))
        })
        .unwrap_or((0, 0));
    let dirty = git(path, &["status", "--porcelain"])
        .map(|s| s.lines().count() as u32)
        .unwrap_or(0);
    let log = git(
        path,
        &[
            "log",
            "-n",
            LIMIT,
            "--format=%x1e%h%x1f%ct%x1f%s",
            "--numstat",
            "HEAD",
        ],
    )
    .map(|s| parse_log(&s))
    .unwrap_or_default();
    let pushed = upstream
        .as_ref()
        .and_then(|_| git(path, &["log", "--format=%h", "@{u}"]))
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default();
    Some(RepoInfo {
        branch,
        upstream,
        ahead,
        behind,
        dirty,
        log,
        pushed,
    })
}

#[derive(Default)]
pub struct Repos {
    cache: HashMap<String, (Instant, Option<RepoInfo>)>,
}

impl Repos {
    pub fn get(&mut self, path: &str) -> Option<RepoInfo> {
        if let Some((at, info)) = self.cache.get(path)
            && at.elapsed() < FRESH
        {
            return info.clone();
        }
        let info = read(path);
        self.cache
            .insert(path.to_string(), (Instant::now(), info.clone()));
        info
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_with_numstat_sums_lines_and_skips_binary_counts() {
        let text = "\u{1e}a1b2c3d\u{1f}1764600000\u{1f}feat: x\n\n3\t1\tsrc/a.rs\n-\t-\timg.png\n2\t0\tb.rs\n\u{1e}e4f5a6b\u{1f}1764599000\u{1f}docs: y\n";
        let log = parse_log(text);
        assert_eq!(log.len(), 2);
        assert_eq!(
            (log[0].hash.as_str(), log[0].added, log[0].removed),
            ("a1b2c3d", 5, 1)
        );
        assert_eq!(
            (log[1].subject.as_str(), log[1].at, log[1].added),
            ("docs: y", 1_764_599_000, 0)
        );
    }

    #[test]
    fn reads_a_real_repository_and_returns_none_elsewhere() {
        let dir = std::env::temp_dir().join(format!("synapse-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.to_str().unwrap();
        assert!(read(p).is_none());
        let run = |args: &[&str]| {
            Command::new("git")
                .arg("-C")
                .arg(p)
                .args(args)
                .output()
                .unwrap()
        };
        run(&["init", "-q", "-b", "main"]);
        run(&["config", "user.name", "t"]);
        run(&["config", "user.email", "t@example.com"]);
        std::fs::write(dir.join("a.txt"), "1\n2\n").unwrap();
        run(&["add", "a.txt"]);
        run(&["commit", "-qm", "feat: first"]);
        std::fs::write(dir.join("b.txt"), "x").unwrap();
        let info = read(p).unwrap();
        assert_eq!(info.branch, "main");
        assert_eq!(info.upstream, None);
        assert_eq!(info.dirty, 1);
        assert_eq!(info.log.len(), 1);
        assert!(info.pushed.is_empty());
        run(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        run(&["config", "branch.main.remote", "origin"]);
        run(&["config", "branch.main.merge", "refs/heads/main"]);
        run(&["config", "remote.origin.url", "."]);
        run(&[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/remotes/origin/*",
        ]);
        let synced = read(p).unwrap();
        assert_eq!(synced.upstream.as_deref(), Some("origin/main"));
        assert!(synced.pushed.contains(&info.log[0].hash));
        run(&["commit", "-qm", "feat: local", "--allow-empty"]);
        let local = read(p).unwrap();
        assert_eq!((local.ahead, local.behind), (1, 0));
        assert!(!local.pushed.contains(&local.log[0].hash));
        assert_eq!(
            (info.log[0].subject.as_str(), info.log[0].added),
            ("feat: first", 2)
        );
    }
}
