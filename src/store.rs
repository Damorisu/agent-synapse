use crate::fmt;
use crate::journal::Journal;
use crate::link::claude::{self, Claude};
use crate::link::codex::{Codex, Session};
use crate::link::git::Repos;
use crate::model::{Actor, Data, Flow, Item, ItemKind, Job, Run, RunState};
use crate::model::{Commit, Repo};
use crate::text;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const STALE_SECS: i64 = 1800;
const QUOTA_WINDOW: f64 = 3600.0;
const LOG_TAIL: usize = 10;
const FILE_CAP: u64 = 256 * 1024;

pub fn home() -> PathBuf {
    std::env::var_os("AGENT_SYNAPSE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".agent-synapse")
        })
}

pub enum Source {
    Demo,
    Live(Box<Store>),
}

impl Source {
    pub fn open(demo: bool) -> Self {
        if demo {
            Source::Demo
        } else {
            Source::Live(Box::new(Store::open(&home())))
        }
    }

    pub fn snapshot(&mut self, now: i64) -> Data {
        match self {
            Source::Demo => crate::demo::data(now),
            Source::Live(store) => store.refresh(now),
        }
    }

    pub fn repo(&mut self, name: &str) -> Option<Repo> {
        match self {
            Source::Demo => None,
            Source::Live(store) => store.repo(name),
        }
    }
}

#[derive(Default)]
struct Files {
    cache: HashMap<PathBuf, (u64, i64, i64, String)>,
}

impl Files {
    fn read(&mut self, path: &Path) -> Option<String> {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(path).ok()?;
        let key = (meta.len(), meta.mtime(), meta.mtime_nsec());
        if let Some((len, mtime, nanos, text)) = self.cache.get(path)
            && (*len, *mtime, *nanos) == key
        {
            return Some(text.clone());
        }
        let bytes = read_tail(path, meta.len())?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        self.cache
            .insert(path.to_path_buf(), (key.0, key.1, key.2, text.clone()));
        Some(text)
    }
}

fn read_tail(path: &Path, len: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    if len > FILE_CAP {
        f.seek(SeekFrom::Start(len - FILE_CAP)).ok()?;
    }
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(buf)
}

#[derive(Default)]
struct Git {
    cache: HashMap<(String, String, String), Vec<String>>,
}

impl Git {
    fn commits(&mut self, project: &str, from: &str, to: &str) -> Vec<String> {
        if from == to {
            return Vec::new();
        }
        let key = (project.to_string(), from.to_string(), to.to_string());
        if let Some(c) = self.cache.get(&key) {
            return c.clone();
        }
        let out = Command::new("git")
            .args([
                "-C",
                project,
                "log",
                "--format=%h",
                &format!("{from}..{to}"),
            ])
            .env("GIT_OPTIONAL_LOCKS", "0")
            .output();
        let list: Vec<String> = match out {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(str::to_string)
                .rev()
                .collect(),
            _ => Vec::new(),
        };
        self.cache.insert(key, list.clone());
        list
    }
}

#[derive(Default)]
struct Pids {
    seen: HashMap<i64, (Instant, bool)>,
}

impl Pids {
    fn alive(&mut self, pid: i64) -> bool {
        if let Some((at, alive)) = self.seen.get(&pid)
            && at.elapsed() < Duration::from_secs(10)
        {
            return *alive;
        }
        let alive = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output()
            .map(|o| !o.stdout.trim_ascii().is_empty())
            .unwrap_or(true);
        self.seen.insert(pid, (Instant::now(), alive));
        alive
    }
}

pub struct Store {
    journal: Journal,
    files: Files,
    git: Git,
    pids: Pids,
    codex: Codex,
    claude: Claude,
    repos: Repos,
    projects: Vec<Project>,
}

struct Project {
    name: String,
    path: String,
    first: f64,
    owners: Vec<(String, String, String)>,
}

struct Bounds {
    since: f64,
    until: f64,
}

fn job_end(j: &JobB) -> f64 {
    j.runs
        .iter()
        .filter_map(|r| r.ended)
        .chain(j.closed.map(|c| c.0))
        .fold(j.started, f64::max)
}

fn log_session(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(16 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    session_id(&String::from_utf8_lossy(&bytes))
}

fn session_id(log: &str) -> Option<String> {
    log.lines()
        .take(40)
        .find_map(|l| l.strip_prefix("session id: "))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn n(v: &Value, k: &str) -> Option<i64> {
    v.get(k)
        .and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)))
}

fn ts(v: &Value) -> f64 {
    v.get("ts").and_then(Value::as_f64).unwrap_or(0.0)
}

fn head(v: &Value) -> Option<String> {
    v.get("git")
        .and_then(|g| g.get("head"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn agent_of(name: &str) -> Actor {
    if name == "agy" {
        Actor::Agy
    } else {
        Actor::Codex
    }
}

#[derive(Default)]
struct RunB {
    id: String,
    role: String,
    agent: String,
    started: f64,
    began: Option<f64>,
    ended: Option<f64>,
    rc: Option<i32>,
    failed: bool,
    out_bytes: Option<i64>,
    pid: Option<i64>,
    archive: Option<String>,
    codex_session: Option<String>,
    shot: Option<String>,
    head_before: Option<String>,
    head_after: Option<String>,
    overlap: bool,
    partial: bool,
}

impl RunB {
    fn key(&self) -> String {
        self.id
            .split_once('.')
            .map(|(_, k)| k.to_string())
            .unwrap_or_else(|| format!("{}.0", self.role))
    }
}

#[derive(Default)]
struct JobB {
    id: String,
    project: String,
    name: String,
    started: f64,
    claude_session: Option<String>,
    runs: Vec<RunB>,
    shots: Vec<(f64, String, String)>,
    errors: Vec<(f64, String)>,
    closed: Option<(f64, bool)>,
    partial: bool,
    imported: bool,
}

struct Quota {
    ts: f64,
    project: String,
    session: Option<String>,
    text: String,
}

fn build(events: &[&Value]) -> (Vec<JobB>, Vec<Quota>) {
    let mut jobs: Vec<JobB> = Vec::new();
    let mut quotas = Vec::new();
    for e in events {
        let kind = e["kind"].as_str().unwrap_or_default();
        let t = ts(e);
        if kind == "quota" {
            quotas.push(Quota {
                ts: t,
                project: s(e, "project").unwrap_or_default(),
                session: s(e, "claude_session"),
                text: s(e, "text").unwrap_or_default(),
            });
            continue;
        }
        let Some(jid) = s(e, "job") else { continue };
        let at = match jobs.iter().position(|j| j.id == jid) {
            Some(i) => i,
            None => {
                jobs.push(JobB {
                    id: jid.clone(),
                    project: s(e, "project").unwrap_or_default(),
                    name: s(e, "job_name").unwrap_or_else(|| "이름 없는 작업".into()),
                    started: t,
                    claude_session: s(e, "claude_session"),
                    partial: kind != "job_open",
                    ..JobB::default()
                });
                jobs.len() - 1
            }
        };
        let job = &mut jobs[at];
        if e.get("source").and_then(Value::as_str) == Some("import") {
            job.imported = true;
        }
        let run_id = s(e, "run");
        let role = s(e, "role").unwrap_or_default();
        let find = |job: &mut JobB| -> Option<usize> {
            match &run_id {
                Some(id) => job.runs.iter().position(|r| &r.id == id),
                None => job
                    .runs
                    .iter()
                    .rposition(|r| r.role == role && r.ended.is_none()),
            }
        };
        match kind {
            "run_start" => {
                let open: Vec<usize> = job
                    .runs
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.role == role && r.ended.is_none() && !r.failed)
                    .map(|(i, _)| i)
                    .collect();
                let overlap = !open.is_empty();
                for i in open {
                    job.runs[i].overlap = true;
                }
                job.runs.push(RunB {
                    id: run_id.clone().unwrap_or_else(|| format!("{jid}.{role}.0")),
                    role: role.clone(),
                    agent: s(e, "agent").unwrap_or_default(),
                    started: t,
                    archive: s(e, "archive"),
                    head_before: head(e),
                    overlap,
                    ..RunB::default()
                });
                if job.claude_session.is_none() {
                    job.claude_session = s(e, "claude_session");
                }
            }
            "exec_begin" | "exec_end" | "run_fail" => {
                let i = match find(job) {
                    Some(i) => i,
                    None => {
                        job.runs.push(RunB {
                            id: run_id.clone().unwrap_or_else(|| format!("{jid}.{role}.0")),
                            role: role.clone(),
                            agent: s(e, "agent").unwrap_or_default(),
                            started: t,
                            partial: true,
                            ..RunB::default()
                        });
                        job.partial = true;
                        job.runs.len() - 1
                    }
                };
                let r = &mut job.runs[i];
                match kind {
                    "exec_begin" => {
                        r.began = Some(t);
                        r.pid = n(e, "pid");
                    }
                    "exec_end" => {
                        r.ended = Some(t);
                        r.rc = n(e, "rc").map(|x| x as i32);
                        r.out_bytes = n(e, "out_bytes");
                        r.codex_session = s(e, "codex_session");
                        r.shot = s(e, "shot");
                        r.head_after = head(e);
                        if r.archive.is_none() {
                            r.archive = s(e, "archive");
                        }
                        if r.agent.is_empty() {
                            r.agent = s(e, "agent").unwrap_or_default();
                        }
                    }
                    _ => {
                        r.failed = true;
                        if r.ended.is_none() {
                            r.ended = Some(t);
                        }
                    }
                }
            }
            "shot" => {
                let path = s(e, "archived")
                    .or_else(|| s(e, "path"))
                    .unwrap_or_default();
                job.shots.push((t, s(e, "name").unwrap_or_default(), path));
            }
            "error" => job.errors.push((t, s(e, "message").unwrap_or_default())),
            "job_close" => {
                job.closed = Some((t, e.get("kept").and_then(Value::as_bool).unwrap_or(false)))
            }
            _ => {}
        }
    }
    (jobs, quotas)
}

fn code_block(text: &str, lines: usize) -> String {
    let tail: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = &tail[tail.len().saturating_sub(lines)..];
    format!("```\n{}\n```", tail.join("\n"))
}

fn stage_of(text: &str) -> Option<u8> {
    text.split("단계")
        .nth(1)?
        .trim()
        .chars()
        .next()?
        .to_digit(10)
        .map(|d| d as u8)
}

impl Store {
    pub fn open(home: &Path) -> Self {
        Store::with(home, Codex::new(), Claude::new())
    }

    pub fn with(home: &Path, codex: Codex, claude: Claude) -> Self {
        Store {
            journal: Journal::new(&home.join("journal")),
            files: Files::default(),
            git: Git::default(),
            pids: Pids::default(),
            codex,
            claude,
            repos: Repos::default(),
            projects: Vec::new(),
        }
    }

    pub fn refresh(&mut self, now: i64) -> Data {
        self.journal.poll();
        let events = self.journal.events();
        let (jobs, quotas) = build(&events);
        let wanted: Vec<(String, i64)> = jobs
            .iter()
            .flat_map(|j| j.runs.iter())
            .filter_map(|r| Some((r.codex_session.clone()?, r.started as i64)))
            .collect();
        self.codex.prefetch(&wanted);
        let mut out = Vec::with_capacity(jobs.len());
        for j in &jobs {
            let since = jobs
                .iter()
                .filter(|o| o.project == j.project && o.started < j.started)
                .map(|o| o.started)
                .fold(f64::MIN, f64::max);
            let end = job_end(j);
            let until = jobs
                .iter()
                .filter(|o| {
                    o.claude_session.is_some()
                        && o.claude_session == j.claude_session
                        && o.started > end
                })
                .map(|o| o.started)
                .fold(f64::MAX, f64::min);
            out.push(self.job(j, &quotas, Bounds { since, until }, now));
        }
        self.index_projects(&jobs, &out);
        out.sort_by_key(|j| std::cmp::Reverse(j.started));
        Data {
            jobs: out,
            repos: Vec::new(),
        }
    }

    fn index_projects(&mut self, raw: &[JobB], jobs: &[Job]) {
        let mut projects: Vec<Project> = Vec::new();
        for (raw_job, job) in raw.iter().zip(jobs) {
            let at = match projects.iter().position(|p| p.path == raw_job.project) {
                Some(i) => i,
                None => {
                    projects.push(Project {
                        name: job.project.clone(),
                        path: raw_job.project.clone(),
                        first: raw_job.started,
                        owners: Vec::new(),
                    });
                    projects.len() - 1
                }
            };
            let p = &mut projects[at];
            p.first = p.first.min(raw_job.started);
            for r in &job.runs {
                for h in &r.commits {
                    p.owners.push((
                        h.clone(),
                        job.id.clone(),
                        format!("{}·{} › {}", r.agent.name(), r.role, job.name),
                    ));
                }
            }
        }
        self.projects = projects;
    }

    pub fn repo(&mut self, name: &str) -> Option<Repo> {
        let p = self.projects.iter().find(|p| p.name == name)?;
        let (path, first, owners) = (p.path.clone(), p.first, p.owners.clone());
        let info = self.repos.get(&path)?;
        let commits = info
            .log
            .iter()
            .map(|e| {
                let owner = owners
                    .iter()
                    .find(|(h, _, _)| h.starts_with(&e.hash) || e.hash.starts_with(h.as_str()));
                Commit {
                    hash: e.hash.clone(),
                    subject: e.subject.clone(),
                    at: e.at,
                    job: owner.map(|o| o.1.clone()),
                    by: owner.map(|o| o.2.clone()),
                    added: e.added,
                    removed: e.removed,
                    pushed: info.pushed.contains(&e.hash),
                    recorded: e.at as f64 >= first,
                }
            })
            .collect();
        Some(Repo {
            project: name.to_string(),
            branch: info.branch,
            upstream: info.upstream,
            ahead: info.ahead,
            behind: info.behind,
            dirty: info.dirty,
            commits,
        })
    }

    fn state(&mut self, job: &JobB, r: &RunB, now: i64) -> RunState {
        if let Some(rc) = r.rc {
            return match (rc, r.out_bytes.unwrap_or(0)) {
                (0, 0) => RunState::Empty,
                (0, _) => RunState::Done,
                (rc, _) => RunState::Failed(rc),
            };
        }
        if r.failed {
            return RunState::Failed(-1);
        }
        if job.closed.is_some() {
            return RunState::Stopped;
        }
        let Some(began) = r.began else {
            return if now - r.started as i64 > 600 {
                RunState::Stopped
            } else {
                RunState::Waiting
            };
        };
        if now - began as i64 > STALE_SECS {
            return RunState::Stale;
        }
        match r.pid {
            Some(pid) if !self.pids.alive(pid) => RunState::Stopped,
            _ => RunState::Running,
        }
    }

    fn live_log(&mut self, job: &JobB, r: &RunB) -> Option<String> {
        self.files.read(
            &Path::new(&job.project)
                .join(".runs")
                .join(format!("{}.log", r.role)),
        )
    }

    fn archived_path(&self, r: &RunB, suffix: &str) -> Option<String> {
        let p = Path::new(r.archive.as_ref()?).join(format!("{}.{suffix}", r.key()));
        p.exists().then(|| p.display().to_string())
    }

    fn archived(&mut self, r: &RunB, suffix: &str) -> Option<String> {
        let dir = r.archive.as_ref()?;
        self.files
            .read(&Path::new(dir).join(format!("{}.{suffix}", r.key())))
    }

    fn job(&mut self, j: &JobB, quotas: &[Quota], bounds: Bounds, now: i64) -> Job {
        let since = bounds.since;
        let mut runs = Vec::new();
        let mut thread = Vec::new();
        let mut commits = Vec::new();
        let quota = quotas.iter().rfind(|q| {
            q.project == j.project
                && q.ts > since
                && q.ts <= j.started
                && j.started - q.ts < QUOTA_WINDOW
                && (q.session.is_none() || q.session == j.claude_session)
        });
        let mut note = quota.map(|q| Item {
            kind: ItemKind::Note,
            from: Actor::Claude,
            to: None,
            role: None,
            at: q.ts as i64,
            until: None,
            tag: "판단".into(),
            meta: Some(format!("quota {}", q.text)),
            body: String::new(),
            steps: Vec::new(),
            evidence: None,
            failed: false,
            source: None,
            log: None,
        });
        let mut last_result = None;
        let mut commands: Option<usize> = None;
        let mut failed_commands = 0;
        let mut first_instruction = None;
        for r in &j.runs {
            let state = self.state(j, r, now);
            let agent = agent_of(&r.agent);
            let instruction = self.archived(r, "in.md");
            if first_instruction.is_none() {
                first_instruction = instruction.clone();
            }
            thread.push(Item {
                kind: ItemKind::Instruction,
                from: Actor::Claude,
                to: Some(agent),
                role: Some(r.role.clone()),
                at: r.started as i64,
                until: None,
                tag: "지시".into(),
                meta: r
                    .partial
                    .then(|| "기록 일부 · 시작 기록이 없다".to_string()),
                body: instruction.unwrap_or_else(|| "지시 기록 없음".into()),
                steps: Vec::new(),
                evidence: None,
                failed: false,
                source: self.archived_path(r, "in.md"),
                log: None,
            });
            let log = if state.active() {
                self.live_log(j, r)
            } else {
                self.archived(r, "log")
            };
            let log_path = if state.active() {
                Some(
                    Path::new(&j.project)
                        .join(".runs")
                        .join(format!("{}.log", r.role))
                        .display()
                        .to_string(),
                )
            } else {
                self.archived_path(r, "log")
            };
            let sid = r
                .codex_session
                .clone()
                .or_else(|| log.as_deref().and_then(session_id))
                .or_else(|| {
                    if state.active() {
                        log_session(
                            &Path::new(&j.project)
                                .join(".runs")
                                .join(format!("{}.log", r.role)),
                        )
                    } else {
                        r.archive.as_ref().and_then(|dir| {
                            log_session(&Path::new(dir).join(format!("{}.log", r.key())))
                        })
                    }
                });
            let session: Option<Session> = sid
                .as_deref()
                .filter(|_| agent == Actor::Codex)
                .and_then(|id| self.codex.session(id, r.started as i64));
            let mut meta = Vec::new();
            match &session {
                Some(se) => {
                    meta.push(se.model.clone().unwrap_or_else(|| agent.name().to_string()));
                    meta.extend(se.effort.clone());
                }
                None => meta.push(agent.name().to_string()),
            }
            if let Some(pid) = r.pid {
                meta.push(format!("pid {pid}"));
            }
            if let Some(sid) = &sid {
                meta.push(format!("세션 {}", sid.chars().take(8).collect::<String>()));
                if session.is_none() && agent == Actor::Codex {
                    meta.push("codex 세션 파일 없음".into());
                }
            }
            if let Some(se) = &session {
                commands = Some(commands.unwrap_or(0) + se.commands());
                failed_commands += se.failed();
            }
            if r.overlap {
                meta.push("겹침 · 같은 역할이 동시에 실행됨 · 결과·로그가 섞였을 수 있음".into());
            }
            let body = match (&log, &session) {
                (Some(l), None) if state.active() || state.failed() => code_block(l, LOG_TAIL),
                (Some(l), Some(se)) if state.failed() && se.failed() == 0 => {
                    code_block(l, LOG_TAIL)
                }
                _ => String::new(),
            };
            let last_step = session
                .as_ref()
                .and_then(Session::last)
                .or_else(|| {
                    log.as_deref().and_then(|l| {
                        l.lines()
                            .rev()
                            .find(|x| !x.trim().is_empty())
                            .map(str::to_string)
                    })
                })
                .map(|x| text::truncate(x.trim(), 120));
            thread.push(Item {
                kind: ItemKind::Work,
                from: agent,
                to: None,
                role: Some(r.role.clone()),
                at: r.began.unwrap_or(r.started) as i64,
                until: if state.active() {
                    None
                } else {
                    r.ended.map(|e| e as i64)
                },
                tag: "작업".into(),
                meta: Some(meta.join(" · ")),
                body,
                steps: session
                    .as_ref()
                    .map(|s| s.steps.clone())
                    .unwrap_or_default(),
                source: sid
                    .as_deref()
                    .filter(|_| agent == Actor::Codex)
                    .and_then(|id| self.codex.path(id, r.started as i64))
                    .map(|p| p.display().to_string())
                    .or_else(|| log_path.clone()),
                log: log_path.clone(),
                evidence: None,
                failed: state.failed(),
            });
            let run_commits = match (&r.head_before, &r.head_after) {
                (Some(a), Some(b)) => Some(self.git.commits(&j.project, a, b)),
                _ => None,
            };
            if let Some(c) = &run_commits {
                commits.extend(c.iter().cloned());
            }
            if let Some(ended) = r.ended.filter(|_| !state.active()) {
                let out = self.archived(r, "out.md").filter(|t| !t.trim().is_empty());
                let shots = j
                    .shots
                    .iter()
                    .filter(|(t, name, _)| {
                        *name == format!("{}-done", r.role)
                            && *t >= r.began.unwrap_or(r.started)
                            && *t <= ended
                    })
                    .count();
                let commit_text = match &run_commits {
                    Some(c) if c.is_empty() => "커밋 0".to_string(),
                    Some(c) => format!("커밋 {} ({})", c.len(), c.join(" ")),
                    None => "커밋 정보 없음 (git 저장소 아님)".to_string(),
                };
                let mut evidence = commit_text;
                if let Some(se) = &session {
                    evidence.push_str(&format!(" · 명령 {} (실패 {})", se.commands(), se.failed()));
                }
                evidence.push_str(&format!(" · 사진 {shots}"));
                if let Some(t) = session.as_ref().and_then(|s| s.tokens) {
                    evidence.push_str(&format!(" · 토큰 {}", fmt::tokens(t)));
                }
                let body = out.clone().unwrap_or_else(|| match state {
                    RunState::Empty => "결과 파일이 비어 있다.".into(),
                    _ => "결과 파일이 없다.".into(),
                });
                if out.is_some() || last_result.is_none() {
                    last_result = Some((text::first_line(&body), evidence.clone()));
                }
                thread.push(Item {
                    kind: ItemKind::Result,
                    from: agent,
                    to: Some(Actor::Claude),
                    role: Some(r.role.clone()),
                    at: ended as i64,
                    until: None,
                    tag: match state {
                        RunState::Done => "✓ rc 0".into(),
                        s => s.label(),
                    },
                    meta: None,
                    body,
                    steps: Vec::new(),
                    evidence: Some(evidence),
                    failed: state.failed(),
                    source: self.archived_path(r, "out.md"),
                    log: None,
                });
            }
            runs.push(Run {
                id: r.id.clone(),
                role: r.role.clone(),
                agent,
                state,
                started: r.started as i64,
                ended: r.ended.map(|e| e as i64),
                tokens: session.as_ref().and_then(|s| s.tokens),
                last_step: if state.active() {
                    Some(last_step.unwrap_or_else(|| {
                        if agent == Actor::Agy {
                            "실행 중 (agy는 끝날 때 결과를 남긴다)".into()
                        } else {
                            "실행 중".into()
                        }
                    }))
                } else {
                    None
                },
                overlap: r.overlap,
                rc: r.rc,
                archive: r.archive.clone(),
                codex_session: sid,
                commits: run_commits.clone().unwrap_or_default(),
            });
        }
        for (t, name, path) in &j.shots {
            let file = Path::new(path)
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.clone());
            let mut it = item_simple(ItemKind::Shot, Actor::Orch, *t as i64, "사진", &file);
            it.source = Some(path.clone());
            thread.push(it);
        }
        for (t, msg) in &j.errors {
            let mut it = item_simple(
                ItemKind::Orch,
                Actor::Orch,
                *t as i64,
                "오류",
                &format!("orch 오류: {msg}"),
            );
            it.failed = true;
            thread.push(it);
        }
        if let Some((t, kept)) = j.closed {
            let body = if kept {
                "close · 실패 파일 보존"
            } else {
                "close · 정리 완료"
            };
            thread.push(item_simple(
                ItemKind::Orch,
                Actor::Orch,
                t as i64,
                "정리",
                body,
            ));
        }
        let active = runs.iter().any(|r| r.state.active());
        let mut flow_linked = false;
        let mut flow_request = None;
        let mut flow_check = None;
        if let Some(sid) = j.claude_session.clone()
            && let Some(home) = self.claude.home_slug(&sid)
        {
            let mut outs: Vec<String> = Vec::new();
            for r in &j.runs {
                outs.push(format!("{}/.runs/{}.out.md", j.project, r.role));
                outs.push(format!(".runs/{}.out.md", r.role));
                if let Some(a) = &r.archive {
                    outs.push(format!("{a}/{}.out.md", r.key()));
                }
            }
            let shots: Vec<String> = j
                .shots
                .iter()
                .filter_map(|(_, _, p)| {
                    Path::new(p)
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                })
                .collect();
            let first_run = j
                .runs
                .iter()
                .map(|r| r.started)
                .reduce(f64::min)
                .unwrap_or(j.started);
            let first_end = j
                .runs
                .iter()
                .filter_map(|r| r.ended)
                .fold(f64::MAX, f64::min);
            let span = claude::Span {
                project: &j.project,
                home: home == claude::slug(&j.project),
                since,
                first_run,
                ended: if active {
                    f64::MAX
                } else {
                    first_end.min(job_end(j))
                },
                until: bounds.until,
                outs: &outs,
                shots: &shots,
            };
            if let Some(c) = self.claude.entries(&sid).map(|e| claude::chain(e, &span)) {
                flow_linked = true;
                if let Some(r) = &c.request {
                    flow_request = Some(text::one_line(&r.text));
                    let mut it =
                        item_simple(ItemKind::Request, Actor::User, r.ts as i64, "요청", &r.text);
                    it.to = Some(Actor::Claude);
                    thread.push(it);
                }
                if !c.notes.is_empty() {
                    let body = c
                        .notes
                        .iter()
                        .map(|e| e.text.trim())
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    let at = c.notes[0].ts as i64;
                    match &mut note {
                        Some(n) => {
                            n.body = body;
                            n.at = n.at.min(at);
                        }
                        None => {
                            note = Some(item_simple(
                                ItemKind::Note,
                                Actor::Claude,
                                at,
                                "판단",
                                &body,
                            ))
                        }
                    }
                }
                if !active {
                    let body = if c.checks.is_empty() {
                        "확인 기록 없음".to_string()
                    } else {
                        c.checks.join(" · ")
                    };
                    let at = c.check_at.unwrap_or_else(|| job_end(j)) as i64;
                    let mut it = item_simple(ItemKind::Check, Actor::Claude, at, "확인", &body);
                    it.failed = c.checks.is_empty();
                    thread.push(it);
                    flow_check = Some(body);
                    if !c.report.is_empty() {
                        let body = c
                            .report
                            .iter()
                            .map(|e| e.text.trim())
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        let mut it = item_simple(
                            ItemKind::Report,
                            Actor::Claude,
                            c.report[0].ts as i64,
                            "보고",
                            &body,
                        );
                        it.to = Some(Actor::User);
                        thread.push(it);
                    }
                }
            }
        }
        thread.extend(note);
        if let Some(path) = j
            .claude_session
            .as_deref()
            .and_then(|sid| self.claude.path(sid))
        {
            for it in thread.iter_mut().filter(|i| {
                matches!(
                    i.kind,
                    ItemKind::Request | ItemKind::Note | ItemKind::Check | ItemKind::Report
                ) && i.source.is_none()
            }) {
                it.source = Some(path.display().to_string());
            }
        }
        thread.sort_by_key(|i| i.at);
        let ended = if active {
            None
        } else {
            runs.iter()
                .filter_map(|r| r.ended)
                .max()
                .or(j.closed.map(|c| c.0 as i64))
        };
        let mut seen_commits = std::collections::HashSet::new();
        commits.retain(|c| seen_commits.insert(c.clone()));
        let shots = j.shots.len();
        let evidence = last_result.as_ref().map(|(_, e)| e.clone());
        Job {
            id: j.id.clone(),
            project: Path::new(&j.project)
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_else(|| j.project.clone()),
            name: j.name.clone(),
            started: j.started as i64,
            ended,
            stage: quota.and_then(|q| stage_of(&q.text)),
            partial: j.partial,
            imported: j.imported,
            runs,
            commits,
            shots,
            commands,
            failed_commands,
            closed: j.closed.map(|c| c.0 as i64),
            claude_session: j.claude_session.clone(),
            flow: Flow {
                linked: flow_linked,
                request: flow_request,
                instruction: first_instruction.map(|t| text::one_line(&t)),
                result: last_result.map(|(r, _)| r),
                evidence,
                check: flow_check,
            },
            thread,
        }
    }
}

fn item_simple(kind: ItemKind, from: Actor, at: i64, tag: &str, body: &str) -> Item {
    Item {
        kind,
        from,
        to: None,
        role: None,
        at,
        until: None,
        tag: tag.into(),
        meta: None,
        body: body.into(),
        steps: Vec::new(),
        evidence: None,
        failed: false,
        source: None,
        log: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn home(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("synapse-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("journal")).unwrap();
        d
    }

    fn write(home: &Path, lines: &[String]) {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("journal/2026-12.jsonl"))
            .unwrap();
        for l in lines {
            writeln!(f, "{l}").unwrap();
        }
    }

    fn ev(ts: f64, kind: &str, extra: &str) -> String {
        format!(
            "{{\"v\":1,\"ts\":{ts},\"kind\":\"{kind}\",\"project\":\"/tmp/demo-proj\",\"job\":\"J1\",\"claude_session\":null{extra}}}"
        )
    }

    #[test]
    fn a_full_job_becomes_a_thread_with_instruction_result_and_close() {
        let h = home("full");
        let arch = h.join("archive/demo~abc/J1");
        std::fs::create_dir_all(&arch).unwrap();
        std::fs::write(arch.join("git.1.in.md"), "# 커밋\n\n커밋한다.").unwrap();
        std::fs::write(arch.join("git.1.out.md"), "커밋했다.\n- a1b2c3d").unwrap();
        std::fs::write(arch.join("git.1.log"), "session id: x\nok\n").unwrap();
        let a = arch.display();
        write(&h, &[
            "{\"v\":1,\"ts\":99,\"kind\":\"quota\",\"project\":\"/tmp/demo-proj\",\"job\":null,\"claude_session\":null,\"text\":\"5h 1% · 7d 2% → 단계 2\"}".into(),
            ev(100.0, "job_open", ",\"job_name\":\"시험\""),
            ev(101.0, "run_start", &format!(",\"run\":\"J1.git.1\",\"role\":\"git\",\"agent\":\"codex\",\"archive\":\"{a}\"")),
            ev(102.0, "exec_begin", ",\"run\":\"J1.git.1\",\"role\":\"git\",\"agent\":\"codex\",\"pid\":1"),
            ev(150.0, "shot", ",\"name\":\"git-done\",\"path\":\"/x/150000-git-done.png\""),
            ev(151.0, "exec_end", ",\"run\":\"J1.git.1\",\"role\":\"git\",\"agent\":\"codex\",\"rc\":0,\"out_bytes\":20,\"codex_session\":\"abcdef12-3\""),
            ev(160.0, "wait_done", ",\"rc\":0"),
            ev(170.0, "job_close", ",\"kept\":false"),
        ]);
        let mut store = Store::with(&h, Codex::at(h.join("codex")), Claude::at(h.join("claude")));
        let data = store.refresh(200);
        let job = &data.jobs[0];
        assert_eq!(job.name, "시험");
        assert_eq!(job.project, "demo-proj");
        assert_eq!(job.state(), RunState::Done);
        assert_eq!(job.stage, Some(2));
        assert_eq!(job.flow.instruction.as_deref(), Some("커밋 · 커밋한다."));
        assert_eq!(job.flow.result.as_deref(), Some("커밋했다."));
        let kinds: Vec<ItemKind> = job.thread.iter().map(|i| i.kind).collect();
        assert_eq!(
            kinds,
            [
                ItemKind::Note,
                ItemKind::Instruction,
                ItemKind::Work,
                ItemKind::Shot,
                ItemKind::Result,
                ItemKind::Orch
            ]
        );
        assert!(
            job.thread[2]
                .meta
                .as_deref()
                .unwrap()
                .contains("세션 abcdef12")
        );
        assert_eq!(job.thread[3].body, "150000-git-done.png");
        assert!(
            job.thread[4]
                .evidence
                .as_deref()
                .unwrap()
                .contains("사진 1")
        );
    }

    #[test]
    fn result_evidence_counts_only_shots_from_its_execution() {
        let h = home("shots");
        write(
            &h,
            &[
                ev(100.0, "job_open", ",\"job_name\":\"사진\""),
                ev(
                    101.0,
                    "shot",
                    ",\"name\":\"git-done\",\"path\":\"/tmp/old.png\"",
                ),
                ev(
                    110.0,
                    "run_start",
                    ",\"run\":\"J1.git.2\",\"role\":\"git\",\"agent\":\"codex\"",
                ),
                ev(
                    120.0,
                    "shot",
                    ",\"name\":\"git-done\",\"path\":\"/tmp/new.png\"",
                ),
                ev(
                    121.0,
                    "exec_end",
                    ",\"run\":\"J1.git.2\",\"role\":\"git\",\"rc\":0,\"out_bytes\":1",
                ),
            ],
        );
        let job = Store::with(&h, Codex::at(h.join("codex")), Claude::at(h.join("claude")))
            .refresh(130)
            .jobs
            .remove(0);
        let result = job
            .thread
            .iter()
            .find(|i| i.kind == ItemKind::Result)
            .unwrap();
        assert!(result.evidence.as_deref().unwrap().ends_with("사진 1"));
        assert_eq!(job.shots, 2);
    }

    #[test]
    fn states_follow_the_spec_table() {
        let h = home("states");
        write(
            &h,
            &[
                ev(100.0, "job_open", ",\"job_name\":\"상태\""),
                ev(
                    101.0,
                    "run_start",
                    ",\"run\":\"J1.a.1\",\"role\":\"a\",\"agent\":\"codex\"",
                ),
                ev(
                    101.0,
                    "run_start",
                    ",\"run\":\"J1.b.1\",\"role\":\"b\",\"agent\":\"agy\"",
                ),
                ev(
                    101.0,
                    "run_start",
                    ",\"run\":\"J1.c.1\",\"role\":\"c\",\"agent\":\"codex\"",
                ),
                ev(
                    101.0,
                    "run_start",
                    ",\"run\":\"J1.d.1\",\"role\":\"d\",\"agent\":\"codex\"",
                ),
                ev(
                    102.0,
                    "exec_begin",
                    ",\"run\":\"J1.a.1\",\"role\":\"a\",\"pid\":999999999",
                ),
                ev(
                    102.0,
                    "exec_begin",
                    ",\"run\":\"J1.b.1\",\"role\":\"b\",\"pid\":1",
                ),
                ev(
                    102.0,
                    "exec_begin",
                    ",\"run\":\"J1.c.1\",\"role\":\"c\",\"pid\":1",
                ),
                ev(
                    110.0,
                    "exec_end",
                    ",\"run\":\"J1.b.1\",\"role\":\"b\",\"rc\":0,\"out_bytes\":0",
                ),
                ev(
                    110.0,
                    "exec_end",
                    ",\"run\":\"J1.c.1\",\"role\":\"c\",\"rc\":2,\"out_bytes\":5",
                ),
                ev(111.0, "run_fail", ",\"run\":\"J1.c.1\",\"role\":\"c\""),
            ],
        );
        let mut store = Store::with(&h, Codex::at(h.join("codex")), Claude::at(h.join("claude")));
        store.pids.seen.insert(999999999, (Instant::now(), false));
        let job = store.refresh(200).jobs.remove(0);
        let states: Vec<RunState> = job.runs.iter().map(|r| r.state).collect();
        assert_eq!(
            states,
            [
                RunState::Stopped,
                RunState::Empty,
                RunState::Failed(2),
                RunState::Waiting
            ]
        );
        let stale = store.refresh(102 + STALE_SECS + 1).jobs.remove(0);
        assert_eq!(stale.runs[3].state, RunState::Stopped);
    }

    #[test]
    fn same_role_overlap_and_partial_jobs_are_marked() {
        let h = home("overlap");
        write(
            &h,
            &[
                ev(
                    101.0,
                    "run_start",
                    ",\"run\":\"J1.docs.1\",\"role\":\"docs\",\"agent\":\"codex\",\"job_name\":\"번역\"",
                ),
                ev(
                    102.0,
                    "run_start",
                    ",\"run\":\"J1.docs.2\",\"role\":\"docs\",\"agent\":\"codex\"",
                ),
                ev(
                    110.0,
                    "exec_end",
                    ",\"run\":\"J1.docs.1\",\"role\":\"docs\",\"rc\":0,\"out_bytes\":3",
                ),
                ev(111.0, "job_close", ",\"kept\":false"),
            ],
        );
        let mut store = Store::with(&h, Codex::at(h.join("codex")), Claude::at(h.join("claude")));
        let job = store.refresh(200).jobs.remove(0);
        assert!(job.partial);
        assert_eq!(job.name, "번역");
        assert!(job.runs.iter().all(|r| r.overlap));
        assert_eq!(job.runs[1].state, RunState::Stopped);
    }

    #[test]
    fn session_lookup_reads_the_head_of_large_logs() {
        let h = home("log-head");
        std::fs::create_dir_all(&h).unwrap();
        let path = h.join("worker.log");
        std::fs::write(
            &path,
            format!(
                "session id: synthetic-session\n{}",
                "x".repeat(FILE_CAP as usize + 1)
            ),
        )
        .unwrap();
        assert_eq!(log_session(&path).as_deref(), Some("synthetic-session"));
        assert!(
            session_id(
                &String::from_utf8(
                    read_tail(&path, std::fs::metadata(&path).unwrap().len()).unwrap()
                )
                .unwrap()
            )
            .is_none()
        );
    }

    #[test]
    fn codex_sessions_add_steps_tokens_and_command_counts() {
        let h = home("codex");
        let sid = "01a23645-f323-7ab3-970f-a8f09949883e";
        let dir = h.join("codex/sessions/2026/11/30");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("rollout-2026-11-30T10-00-00-{sid}.jsonl")),
            concat!(
                "{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-test\",\"effort\":\"low\"}}\n",
                "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"CommandExecution\",\"command\":[\"/bin/zsh\",\"-lc\",\"cargo test\"],\"exit_code\":1,\"duration\":{\"secs\":2,\"nanos\":0}}}}\n",
                "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"CommandExecution\",\"command\":[\"/bin/zsh\",\"-lc\",\"git commit -m x\"],\"exit_code\":0,\"duration\":{\"secs\":0,\"nanos\":1}}}}\n",
                "{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"total_token_usage\":{\"total_tokens\":12345}}}}\n",
                "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\n"
            ),
        )
        .unwrap();
        write(
            &h,
            &[
                ev(100.0, "job_open", ",\"job_name\":\"연결\""),
                ev(
                    101.0,
                    "run_start",
                    ",\"run\":\"J1.git.1\",\"role\":\"git\",\"agent\":\"codex\"",
                ),
                ev(
                    102.0,
                    "exec_begin",
                    ",\"run\":\"J1.git.1\",\"role\":\"git\",\"pid\":1",
                ),
                ev(
                    150.0,
                    "exec_end",
                    &format!(
                        ",\"run\":\"J1.git.1\",\"role\":\"git\",\"rc\":0,\"out_bytes\":3,\"codex_session\":\"{sid}\""
                    ),
                ),
            ],
        );
        let job = Store::with(&h, Codex::at(h.join("codex")), Claude::at(h.join("claude")))
            .refresh(200)
            .jobs
            .remove(0);
        assert_eq!(job.commands, Some(2));
        assert_eq!(job.failed_commands, 1);
        assert_eq!(job.tokens(), 12_345);
        let work = job
            .thread
            .iter()
            .find(|i| i.kind == ItemKind::Work)
            .unwrap();
        assert_eq!(work.steps.len(), 2);
        assert!(work.meta.as_deref().unwrap().starts_with("gpt-test · low"));
        let result = job
            .thread
            .iter()
            .find(|i| i.kind == ItemKind::Result)
            .unwrap();
        assert!(
            result
                .evidence
                .as_deref()
                .unwrap()
                .contains("명령 2 (실패 1)")
        );
        assert!(result.evidence.as_deref().unwrap().contains("토큰 12.3k"));
    }

    #[test]
    fn a_quota_check_belongs_only_to_the_next_job_of_its_project() {
        let h = home("quota");
        let q = "{\"v\":1,\"ts\":99,\"kind\":\"quota\",\"project\":\"/tmp/demo-proj\",\"job\":null,\"claude_session\":null,\"text\":\"→ 단계 1\"}";
        write(&h, &[
            q.into(),
            ev(100.0, "job_open", ",\"job_name\":\"첫째\""),
            "{\"v\":1,\"ts\":200,\"kind\":\"job_open\",\"project\":\"/tmp/demo-proj\",\"job\":\"J2\",\"claude_session\":null,\"job_name\":\"둘째\"}".into(),
        ]);
        let data =
            Store::with(&h, Codex::at(h.join("codex")), Claude::at(h.join("claude"))).refresh(300);
        let first = data.jobs.iter().find(|j| j.name == "첫째").unwrap();
        let second = data.jobs.iter().find(|j| j.name == "둘째").unwrap();
        assert_eq!(first.stage, Some(1));
        assert_eq!(second.stage, None);
        assert!(second.thread.iter().all(|i| i.kind != ItemKind::Note));
    }

    #[test]
    fn claude_session_adds_request_decision_check_and_report() {
        let h = home("claude");
        let dir = h.join("claude/-tmp-demo-proj");
        std::fs::create_dir_all(&dir).unwrap();
        let at = |secs: i64| {
            chrono::DateTime::from_timestamp(secs, 0)
                .unwrap()
                .to_rfc3339()
        };
        let lines = [
            format!(
                "{{\"timestamp\":\"{}\",\"type\":\"user\",\"origin\":{{\"kind\":\"human\"}},\"message\":{{\"content\":\"커밋해 줘\"}}}}",
                at(100)
            ),
            format!(
                "{{\"timestamp\":\"{}\",\"type\":\"assistant\",\"message\":{{\"id\":\"a\",\"content\":[{{\"type\":\"text\",\"text\":\"codex에게 맡긴다.\"}}]}}}}",
                at(101)
            ),
            format!(
                "{{\"timestamp\":\"{}\",\"type\":\"assistant\",\"message\":{{\"id\":\"b\",\"content\":[{{\"type\":\"tool_use\",\"name\":\"Bash\",\"input\":{{\"command\":\"cat .runs/git.out.md\"}}}}]}}}}",
                at(160)
            ),
            format!(
                "{{\"timestamp\":\"{}\",\"type\":\"assistant\",\"message\":{{\"id\":\"c\",\"content\":[{{\"type\":\"text\",\"text\":\"커밋했습니다.\"}}]}}}}",
                at(180)
            ),
        ];
        std::fs::write(dir.join("S1.jsonl"), lines.join("\n") + "\n").unwrap();
        let ev2 = |ts: f64, kind: &str, extra: &str| {
            format!(
                "{{\"v\":1,\"ts\":{ts},\"kind\":\"{kind}\",\"project\":\"/tmp/demo-proj\",\"job\":\"J1\",\"claude_session\":\"S1\"{extra}}}"
            )
        };
        write(
            &h,
            &[
                ev2(99.0, "job_open", ",\"job_name\":\"커밋\""),
                ev2(
                    102.0,
                    "run_start",
                    ",\"run\":\"J1.git.1\",\"role\":\"git\",\"agent\":\"codex\"",
                ),
                ev2(
                    150.0,
                    "exec_end",
                    ",\"run\":\"J1.git.1\",\"role\":\"git\",\"rc\":0,\"out_bytes\":4",
                ),
                ev2(170.0, "job_close", ",\"kept\":false"),
            ],
        );
        let job = Store::with(&h, Codex::at(h.join("codex")), Claude::at(h.join("claude")))
            .refresh(300)
            .jobs
            .remove(0);
        assert!(job.flow.linked);
        assert_eq!(job.flow.request.as_deref(), Some("커밋해 줘"));
        assert_eq!(job.flow.check.as_deref(), Some("out.md 읽음"));
        let kinds: Vec<ItemKind> = job.thread.iter().map(|i| i.kind).collect();
        assert_eq!(
            kinds,
            [
                ItemKind::Request,
                ItemKind::Note,
                ItemKind::Instruction,
                ItemKind::Work,
                ItemKind::Result,
                ItemKind::Check,
                ItemKind::Orch,
                ItemKind::Report
            ]
        );
        assert_eq!(job.thread.last().unwrap().body, "커밋했습니다.");
    }

    #[test]
    fn commits_are_labelled_by_run_outside_job_or_before_records() {
        let h = home("repo");
        let repo = h.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        let p = repo.to_str().unwrap().to_string();
        let git = |args: &[&str], when: i64| {
            let o = Command::new("git")
                .arg("-C")
                .arg(&p)
                .args(args)
                .env("GIT_AUTHOR_DATE", format!("@{when} +0000"))
                .env("GIT_COMMITTER_DATE", format!("@{when} +0000"))
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        git(&["init", "-q", "-b", "main"], 0);
        git(&["config", "user.name", "t"], 0);
        git(&["config", "user.email", "t@example.com"], 0);
        git(
            &[
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "chore: before records",
            ],
            1_990,
        );
        let before = git(&["rev-parse", "HEAD"], 0);
        git(
            &["commit", "-q", "--allow-empty", "-m", "feat: by worker"],
            2_100,
        );
        let after = git(&["rev-parse", "HEAD"], 0);
        git(
            &["commit", "-q", "--allow-empty", "-m", "fix: outside"],
            2_500,
        );
        let e = |ts: f64, kind: &str, extra: &str| {
            format!(
                "{{\"v\":1,\"ts\":{ts},\"kind\":\"{kind}\",\"project\":\"{p}\",\"job\":\"J1\",\"claude_session\":null{extra}}}"
            )
        };
        write(
            &h,
            &[
                e(2_000.0, "job_open", ",\"job_name\":\"작업\""),
                e(
                    2_001.0,
                    "run_start",
                    &format!(
                        ",\"run\":\"J1.git.1\",\"role\":\"git\",\"agent\":\"codex\",\"git\":{{\"head\":\"{before}\"}}"
                    ),
                ),
                e(
                    2_200.0,
                    "exec_end",
                    &format!(
                        ",\"run\":\"J1.git.1\",\"role\":\"git\",\"rc\":0,\"out_bytes\":1,\"git\":{{\"head\":\"{after}\"}}"
                    ),
                ),
            ],
        );
        let mut store = Store::with(&h, Codex::at(h.join("codex")), Claude::at(h.join("claude")));
        let data = store.refresh(3_000);
        assert!(data.repos.is_empty());
        let repo = store.repo("proj").unwrap();
        let r = &repo;
        assert_eq!((r.branch.as_str(), r.upstream.as_deref()), ("main", None));
        let label = |subject: &str| {
            let c = r.commits.iter().find(|c| c.subject == subject).unwrap();
            (c.by.clone(), c.recorded)
        };
        assert_eq!(
            label("feat: by worker"),
            (Some("codex·git › 작업".into()), true)
        );
        assert_eq!(label("fix: outside"), (None, true));
        assert_eq!(label("chore: before records"), (None, false));
        assert_eq!(data.jobs[0].runs[0].commits.len(), 1);
    }
}
