#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Actor {
    User,
    Claude,
    Codex,
    Agy,
    Orch,
}

impl Actor {
    pub fn name(self) -> &'static str {
        match self {
            Actor::User => "사용자",
            Actor::Claude => "claude",
            Actor::Codex => "codex",
            Actor::Agy => "agy",
            Actor::Orch => "orch",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RunState {
    Waiting,
    Running,
    Done,
    Empty,
    Failed(i32),
    Stopped,
    Stale,
}

impl RunState {
    pub fn symbol(self) -> &'static str {
        match self {
            RunState::Waiting => "…",
            RunState::Running => "⠋",
            RunState::Done => "✓",
            RunState::Empty => "!",
            RunState::Failed(_) => "✗",
            RunState::Stopped => "■",
            RunState::Stale => "?",
        }
    }

    pub fn label(self) -> String {
        match self {
            RunState::Waiting => "… 대기".into(),
            RunState::Running => "실행 중".into(),
            RunState::Done => "✓".into(),
            RunState::Empty => "! 결과 없음".into(),
            RunState::Failed(rc) if rc < 0 => "✗ 실패".into(),
            RunState::Failed(rc) => format!("✗ rc {rc}"),
            RunState::Stopped => "■ 중단".into(),
            RunState::Stale => "? 응답 없음".into(),
        }
    }

    pub fn severity(self) -> u8 {
        match self {
            RunState::Done => 0,
            RunState::Waiting => 1,
            RunState::Running => 2,
            RunState::Empty => 3,
            RunState::Stopped => 4,
            RunState::Stale => 5,
            RunState::Failed(_) => 6,
        }
    }

    pub fn active(self) -> bool {
        matches!(self, RunState::Waiting | RunState::Running)
    }

    pub fn failed(self) -> bool {
        matches!(
            self,
            RunState::Failed(_) | RunState::Empty | RunState::Stopped | RunState::Stale
        )
    }
}

#[derive(Clone, Debug)]
pub struct Run {
    pub id: String,
    pub role: String,
    pub agent: Actor,
    pub state: RunState,
    pub started: i64,
    pub ended: Option<i64>,
    pub tokens: Option<u64>,
    pub last_step: Option<String>,
    pub overlap: bool,
    pub rc: Option<i32>,
    pub archive: Option<String>,
    pub codex_session: Option<String>,
    pub commits: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemKind {
    Request,
    Note,
    Instruction,
    Work,
    Result,
    Shot,
    Check,
    Orch,
    Report,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StepKind {
    Command,
    Wait,
    Message,
    File,
    Image,
    Tool,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub kind: StepKind,
    pub text: String,
    pub rc: Option<i32>,
    pub secs: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: ItemKind,
    pub from: Actor,
    pub to: Option<Actor>,
    pub role: Option<String>,
    pub at: i64,
    pub until: Option<i64>,
    pub tag: String,
    pub meta: Option<String>,
    pub body: String,
    pub steps: Vec<Step>,
    pub evidence: Option<String>,
    pub failed: bool,
    pub source: Option<String>,
    pub log: Option<String>,
}

impl Item {
    pub fn title(&self) -> String {
        let role = self
            .role
            .as_ref()
            .map(|r| format!(" · {r}"))
            .unwrap_or_default();
        let to = self
            .to
            .map(|t| format!(" → {}", t.name()))
            .unwrap_or_default();
        match self.kind {
            ItemKind::Work => format!("{}{role} 작업", self.from.name()),
            ItemKind::Shot => format!("▣ {}", self.body),
            ItemKind::Check => "claude 확인".to_string(),
            ItemKind::Orch => "orch".to_string(),
            _ => format!("{}{to}{role}", self.from.name()),
        }
    }

    pub fn key(&self) -> bool {
        self.failed
            || matches!(
                self.kind,
                ItemKind::Instruction | ItemKind::Result | ItemKind::Shot | ItemKind::Report
            )
    }
}

#[derive(Clone, Debug, Default)]
pub struct Flow {
    pub linked: bool,
    pub request: Option<String>,
    pub instruction: Option<String>,
    pub result: Option<String>,
    pub evidence: Option<String>,
    pub check: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Job {
    pub id: String,
    pub project: String,
    pub name: String,
    pub started: i64,
    pub ended: Option<i64>,
    pub stage: Option<u8>,
    pub partial: bool,
    pub imported: bool,
    pub runs: Vec<Run>,
    pub commits: Vec<String>,
    pub shots: usize,
    pub commands: Option<usize>,
    pub failed_commands: usize,
    pub closed: Option<i64>,
    pub claude_session: Option<String>,
    pub flow: Flow,
    pub thread: Vec<Item>,
}

impl Job {
    pub fn state(&self) -> RunState {
        self.runs
            .iter()
            .map(|r| r.state)
            .max_by_key(|s| s.severity())
            .unwrap_or(RunState::Stopped)
    }

    pub fn active(&self) -> bool {
        self.runs.iter().any(|r| r.state.active())
    }

    pub fn tokens(&self) -> u64 {
        self.runs.iter().filter_map(|r| r.tokens).sum()
    }

    pub fn duration(&self, now: i64) -> i64 {
        self.ended.unwrap_or(now) - self.started
    }

    pub fn done_runs(&self) -> usize {
        self.runs
            .iter()
            .filter(|r| r.state == RunState::Done)
            .count()
    }

    pub fn has_agent(&self, agent: Actor) -> bool {
        self.runs.iter().any(|r| r.agent == agent)
    }
}

#[derive(Clone, Debug)]
pub struct Commit {
    pub hash: String,
    pub subject: String,
    pub at: i64,
    pub job: Option<String>,
    pub by: Option<String>,
    pub added: u32,
    pub removed: u32,
    pub pushed: bool,
    pub recorded: bool,
}

#[derive(Clone, Debug)]
pub struct Repo {
    pub project: String,
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub dirty: u32,
    pub commits: Vec<Commit>,
}

#[derive(Clone, Debug, Default)]
pub struct Data {
    pub jobs: Vec<Job>,
    pub repos: Vec<Repo>,
}

impl Data {
    pub fn projects(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .jobs
            .iter()
            .map(|j| j.project.clone())
            .chain(self.repos.iter().map(|r| r.project.clone()))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    pub fn job(&self, id: &str) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == id)
    }
}
