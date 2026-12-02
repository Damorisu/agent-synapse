mod draw;
mod layout;
mod screenshot;
mod scroll;
mod theme;

use crate::model::{Actor, Data, Job, RunState};
use crate::store::Source;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseEventKind,
};
use scroll::Scroll;
use std::collections::{HashMap, HashSet};
use std::io;
use std::time::{Duration, Instant};

pub use screenshot::Theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Jobs,
    Thread,
    Commits,
    Help,
    Log,
}

pub struct LogView {
    pub path: String,
    pub title: String,
    pub lines: Vec<String>,
    pub scroll: Scroll,
    pub follow: bool,
}

const LOG_LINES: usize = 2000;

fn read_log(path: &str) -> Vec<String> {
    let text = std::fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[lines.len().saturating_sub(LOG_LINES)..].to_vec()
}

fn pipe(cmd: &str, args: &[&str], input: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let ok = child
        .stdin
        .take()
        .is_some_and(|mut i| i.write_all(input.as_bytes()).is_ok());
    child.wait().is_ok_and(|s| s.success()) && ok
}

fn open_file(path: &str) -> bool {
    let text = [".md", ".log", ".jsonl", ".txt"]
        .iter()
        .any(|e| path.ends_with(e));
    let mut cmd = std::process::Command::new("open");
    if text {
        cmd.arg("-t");
    }
    cmd.arg(path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}

pub fn matches(job: &Job, query: &str) -> bool {
    let q = query.to_lowercase();
    let hit = |t: &str| t.to_lowercase().contains(&q);
    hit(&job.name)
        || hit(&job.project)
        || job
            .thread
            .iter()
            .any(|i| hit(&i.body) || i.steps.iter().any(|s| hit(&s.text)))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StatusFilter {
    All,
    Running,
    Done,
    Failed,
}

impl StatusFilter {
    fn next(self) -> Self {
        match self {
            StatusFilter::All => StatusFilter::Running,
            StatusFilter::Running => StatusFilter::Done,
            StatusFilter::Done => StatusFilter::Failed,
            StatusFilter::Failed => StatusFilter::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            StatusFilter::All => "전체",
            StatusFilter::Running => "실행 중",
            StatusFilter::Done => "성공",
            StatusFilter::Failed => "실패",
        }
    }
}

pub struct Opts {
    pub demo: bool,
    pub view: View,
    pub job: Option<String>,
    pub mouse: bool,
    pub follow: bool,
    pub here: Option<String>,
}

pub struct App {
    pub data: Data,
    pub now: i64,
    pub tick: usize,
    pub view: View,
    pub back: View,
    pub jobs: Scroll,
    pub threads: HashMap<String, Scroll>,
    pub commits: Scroll,
    pub open: Option<String>,
    pub expanded: HashSet<(String, usize)>,
    pub raw: bool,
    pub project: Option<String>,
    pub here: Option<String>,
    pub agent: Option<Actor>,
    pub status: StatusFilter,
    pub follow_new: bool,
    pub seen: HashSet<String>,
    pub flash: Option<(String, Instant)>,
    pub quit: bool,
    pub source: Source,
    pub size: (u16, u16),
    pub search: Option<String>,
    pub typing: Option<String>,
    pub log: Option<LogView>,
}

impl App {
    pub fn new(opts: &Opts, mut source: Source, now: i64, size: (u16, u16)) -> Self {
        let data = source.snapshot(now);
        let seen = data.jobs.iter().map(|j| j.id.clone()).collect();
        App {
            data,
            now,
            tick: 0,
            view: View::Jobs,
            back: View::Jobs,
            jobs: Scroll::default(),
            threads: HashMap::new(),
            commits: Scroll::default(),
            open: None,
            expanded: HashSet::new(),
            raw: false,
            project: opts.here.clone(),
            here: opts.here.clone(),
            agent: None,
            status: StatusFilter::All,
            follow_new: opts.follow,
            seen,
            flash: None,
            quit: false,
            source,
            search: None,
            typing: None,
            log: None,
            size,
        }
    }

    pub fn keep(&self, job: &Job) -> bool {
        if self.search.as_deref().is_some_and(|q| !matches(job, q)) {
            return false;
        }
        if self.project.as_ref().is_some_and(|p| *p != job.project) {
            return false;
        }
        if self.agent.is_some_and(|a| !job.has_agent(a)) {
            return false;
        }
        match self.status {
            StatusFilter::All => true,
            StatusFilter::Running => job.active(),
            StatusFilter::Done => job.state() == RunState::Done,
            StatusFilter::Failed => job.state().failed(),
        }
    }

    pub fn hidden(&self) -> usize {
        self.data.jobs.iter().filter(|j| !self.keep(j)).count()
    }

    pub fn open_job(&self) -> Option<&Job> {
        self.open.as_deref().and_then(|id| self.data.job(id))
    }

    pub fn selected_job(&self) -> Option<&Job> {
        layout::ordered_jobs(self).get(self.jobs.sel).copied()
    }

    pub fn commit_project(&self) -> Option<String> {
        self.project
            .clone()
            .or_else(|| self.selected_job().map(|j| j.project.clone()))
            .or_else(|| self.data.repos.first().map(|r| r.project.clone()))
    }

    pub fn open_thread(&mut self, id: &str) {
        self.open = Some(id.to_string());
        self.view = View::Thread;
        let Some(q) = self.search.clone().map(|q| q.to_lowercase()) else {
            return;
        };
        let hit = self.open_job().and_then(|j| {
            j.thread.iter().position(|i| {
                i.body.to_lowercase().contains(&q)
                    || i.steps.iter().any(|s| s.text.to_lowercase().contains(&q))
            })
        });
        if let Some(i) = hit {
            self.nav(|s, h, v| s.jump(h, v, i));
        }
    }

    pub fn find_job(&self, key: &str) -> Option<String> {
        self.data
            .jobs
            .iter()
            .find(|j| j.id == key || j.name == key)
            .map(|j| j.id.clone())
    }

    fn say(&mut self, msg: impl Into<String>) {
        self.flash = Some((msg.into(), Instant::now()));
    }

    pub fn flash_text(&self) -> Option<&str> {
        self.flash
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(3))
            .map(|(m, _)| m.as_str())
    }

    pub fn geometry(&self, view: View) -> (usize, usize) {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let width = w.saturating_sub(4);
        let body = h.saturating_sub(1);
        let rows = match view {
            View::Jobs => {
                let list = if draw::show_preview(h) {
                    body - draw::PREVIEW_H
                } else {
                    body
                };
                list.saturating_sub(3)
            }
            _ => body.saturating_sub(2),
        };
        (width, rows)
    }

    fn scroll_mut(&mut self, view: View) -> &mut Scroll {
        match view {
            View::Thread => {
                let id = self.open.clone().unwrap_or_default();
                self.threads.entry(id).or_default()
            }
            View::Commits => &mut self.commits,
            View::Jobs | View::Help | View::Log => &mut self.jobs,
        }
    }

    fn nav(&mut self, f: impl FnOnce(&mut Scroll, &[usize], usize)) {
        let view = if self.view == View::Help {
            return;
        } else {
            self.view
        };
        let (width, rows) = self.geometry(view);
        let h = layout::heights(&layout::blocks_for(self, view, width));
        f(self.scroll_mut(view), &h, rows);
    }

    fn toggle_expand(&mut self) {
        let Some(id) = self.open.clone() else { return };
        let (width, rows) = self.geometry(View::Thread);
        let before = layout::heights(&layout::blocks_for(self, View::Thread, width));
        let sel = self.threads.entry(id.clone()).or_default().sel;
        let row = self.threads[&id].anchor(&before);
        let key = (id.clone(), sel);
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
        let after = layout::heights(&layout::blocks_for(self, View::Thread, width));
        if let Some(s) = self.threads.get_mut(&id) {
            s.restore(&after, rows, row);
        }
    }

    fn jump_key(&mut self, forward: bool, only_instructions: bool) {
        let Some(job) = self.open_job() else { return };
        let marks: Vec<bool> = job
            .thread
            .iter()
            .map(|i| {
                if only_instructions {
                    i.kind == crate::model::ItemKind::Instruction
                } else {
                    i.key()
                }
            })
            .collect();
        let sel = self.threads.get(&job.id).map(|s| s.sel).unwrap_or(0);
        let target = if forward {
            (sel + 1..marks.len()).find(|&i| marks[i])
        } else {
            (0..sel).rev().find(|&i| marks[i])
        };
        if let Some(t) = target {
            self.nav(|s, h, v| s.jump(h, v, t));
        }
    }

    fn cycle_project(&mut self) {
        let mut options: Vec<Option<String>> = vec![None];
        if let Some(h) = &self.here {
            options.push(Some(h.clone()));
        }
        for p in self.data.projects() {
            if self.here.as_ref() != Some(&p) {
                options.push(Some(p));
            }
        }
        let at = options.iter().position(|o| *o == self.project).unwrap_or(0);
        self.project = options[(at + 1) % options.len()].clone();
        self.jobs = Scroll::default();
        self.commits = Scroll::default();
        self.load_repo();
    }

    pub fn load_repo(&mut self) {
        if self.view != View::Commits {
            return;
        }
        let Some(name) = self.commit_project() else {
            return;
        };
        if let Some(repo) = self.source.repo(&name) {
            self.data.repos.retain(|r| r.project != name);
            self.data.repos.push(repo);
        }
    }

    fn cycle_agent(&mut self) {
        self.agent = match self.agent {
            None => Some(Actor::Codex),
            Some(Actor::Codex) => Some(Actor::Agy),
            _ => None,
        };
        self.jobs = Scroll::default();
    }

    pub fn reload(&mut self, now: i64) {
        let open_len = self.open_job().map(|j| j.thread.len());
        self.now = now;
        self.data = self.source.snapshot(now);
        self.load_repo();
        if let (Some(before), Some(after)) = (open_len, self.open_job().map(|j| j.thread.len()))
            && after > before
            && self.view == View::Thread
        {
            self.nav(|s, h, v| s.appended(h, v, after - before));
        }
        let mut fresh = Vec::new();
        for j in &self.data.jobs {
            if self.seen.insert(j.id.clone()) && j.active() {
                fresh.push(j.id.clone());
            }
        }
        if self.follow_new
            && let Some(id) = fresh.first().cloned()
        {
            self.open_thread(&id);
            self.nav(|s, h, v| s.end(h, v));
        }
    }

    fn selected_item(&self) -> Option<&crate::model::Item> {
        let job = self.open_job()?;
        let sel = self.threads.get(&job.id).map(|s| s.sel).unwrap_or(0);
        job.thread.get(sel)
    }

    fn open_log(&mut self) {
        let Some(job) = self.open_job() else { return };
        let sel = self.threads.get(&job.id).map(|s| s.sel).unwrap_or(0);
        let pick = job.thread[..sel.saturating_add(1).min(job.thread.len())]
            .iter()
            .rev()
            .chain(job.thread.iter())
            .find(|i| i.log.is_some());
        let Some(item) = pick else {
            self.say("이 작업에는 로그가 없습니다");
            return;
        };
        let path = item.log.clone().unwrap_or_default();
        let title = format!(
            "로그 · {} · {}",
            item.title(),
            path.rsplit('/').next().unwrap_or_default()
        );
        let lines = read_log(&path);
        let mut scroll = Scroll::default();
        let h = vec![1; lines.len()];
        let (_, rows) = self.geometry(View::Log);
        scroll.end(&h, rows);
        self.log = Some(LogView {
            path,
            title,
            lines,
            scroll,
            follow: false,
        });
        self.back = self.view;
        self.view = View::Log;
    }

    pub fn refresh_log(&mut self) {
        let (_, rows) = self.geometry(View::Log);
        if let Some(log) = self.log.as_mut().filter(|l| l.follow) {
            log.lines = read_log(&log.path);
            let h = vec![1; log.lines.len()];
            log.scroll.end(&h, rows);
        }
    }

    fn type_key(&mut self, k: KeyEvent) {
        let Some(text) = self.typing.as_mut() else {
            return;
        };
        match k.code {
            KeyCode::Esc => self.typing = None,
            KeyCode::Enter => {
                let q = self.typing.take().unwrap_or_default();
                self.search = (!q.trim().is_empty()).then(|| q.trim().to_string());
                self.jobs = Scroll::default();
                self.view = View::Jobs;
                let n = layout::ordered_jobs(self).len();
                if let Some(q) = &self.search {
                    self.say(format!("찾기 \"{q}\" · {n}개"));
                }
            }
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Char(c) => text.push(c),
            _ => {}
        }
    }

    fn log_key(&mut self, k: KeyEvent) {
        let (_, rows) = self.geometry(View::Log);
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let Some(log) = self.log.as_mut() else {
            self.view = View::Thread;
            return;
        };
        let h = vec![1; log.lines.len()];
        let s = &mut log.scroll;
        match k.code {
            KeyCode::Esc | KeyCode::Left | KeyCode::Char('l') => {
                self.view = self.back;
            }
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('j') | KeyCode::Down => s.down(&h, rows),
            KeyCode::Char('k') | KeyCode::Up => s.up(&h, rows),
            KeyCode::Char('d') if ctrl => s.page(&h, rows, true, true),
            KeyCode::Char('u') if ctrl => s.page(&h, rows, false, true),
            KeyCode::Char(' ') | KeyCode::PageDown => s.page(&h, rows, true, false),
            KeyCode::Char('b') | KeyCode::PageUp => s.page(&h, rows, false, false),
            KeyCode::Char('g') | KeyCode::Home => s.home(),
            KeyCode::Char('G') | KeyCode::End => s.end(&h, rows),
            KeyCode::Char('F') => {
                log.follow = !log.follow;
                let m = if log.follow {
                    "로그 끝 따라가기 켬"
                } else {
                    "로그 끝 따라가기 끔"
                };
                self.say(m);
                self.refresh_log();
            }
            KeyCode::Char('y') => {
                let path = log.path.clone();
                let ok = pipe("pbcopy", &[], &path);
                self.say(if ok {
                    format!("경로 복사: {path}")
                } else {
                    "복사 실패 (pbcopy)".into()
                });
            }
            KeyCode::Char('o') => {
                let path = log.path.clone();
                let ok = open_file(&path);
                self.say(if ok {
                    format!("열기: {path}")
                } else {
                    "열기 실패".into()
                });
            }
            _ => {}
        }
    }

    pub fn key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && k.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if self.typing.is_some() {
            self.type_key(k);
            return;
        }
        if self.view == View::Log {
            self.log_key(k);
            return;
        }
        if self.view == View::Help {
            match k.code {
                KeyCode::Char('q') => self.quit = true,
                _ => self.view = self.back,
            }
            return;
        }
        match k.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('?') => {
                self.back = self.view;
                self.view = View::Help;
            }
            KeyCode::Char('r') => {
                let now = chrono::Local::now().timestamp();
                self.reload(now);
                self.say("다시 읽음");
            }
            KeyCode::Char('F') => {
                self.follow_new = !self.follow_new;
                let m = if self.follow_new {
                    "자동 따라가기 켬"
                } else {
                    "자동 따라가기 끔"
                };
                self.say(m);
            }
            KeyCode::Char('p') => self.cycle_project(),
            KeyCode::Char('/') if matches!(self.view, View::Jobs | View::Thread) => {
                self.typing = Some(self.search.clone().unwrap_or_default());
            }
            KeyCode::Char('o') if self.view == View::Thread => {
                match self.selected_item().and_then(|i| i.source.clone()) {
                    Some(p) => {
                        let ok = open_file(&p);
                        self.say(if ok {
                            format!("열기: {p}")
                        } else {
                            "열기 실패".into()
                        });
                    }
                    None => self.say("이 항목에는 원본 파일이 없습니다"),
                }
            }
            KeyCode::Char('y') if self.view == View::Thread => {
                match self.selected_item().and_then(|i| i.source.clone()) {
                    Some(p) => {
                        let ok = pipe("pbcopy", &[], &p);
                        self.say(if ok {
                            format!("경로 복사: {p}")
                        } else {
                            "복사 실패 (pbcopy)".into()
                        });
                    }
                    None => self.say("이 항목에는 원본 파일이 없습니다"),
                }
            }
            KeyCode::Char('Y') if self.view == View::Thread => {
                if let Some(job) = self.open_job() {
                    let md = crate::show::markdown(job, self.now);
                    let ok = pipe("pbcopy", &[], &md);
                    self.say(if ok {
                        "스레드를 Markdown으로 복사했습니다"
                    } else {
                        "복사 실패 (pbcopy)"
                    });
                }
            }
            KeyCode::Char('l') if self.view == View::Thread => self.open_log(),
            KeyCode::Tab | KeyCode::BackTab => {
                self.view = if self.view == View::Commits {
                    View::Jobs
                } else {
                    View::Commits
                };
                self.load_repo();
            }
            KeyCode::Esc if self.view == View::Jobs && self.search.is_some() => {
                self.search = None;
                self.jobs = Scroll::default();
                self.say("찾기 해제");
            }
            KeyCode::Esc | KeyCode::Left => {
                if matches!(self.view, View::Thread | View::Commits) {
                    self.view = View::Jobs;
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.nav(|s, h, v| s.down(h, v)),
            KeyCode::Char('k') | KeyCode::Up => self.nav(|s, h, v| s.up(h, v)),
            KeyCode::Char('d') if ctrl => self.nav(|s, h, v| s.page(h, v, true, true)),
            KeyCode::Char('u') if ctrl => self.nav(|s, h, v| s.page(h, v, false, true)),
            KeyCode::Char(' ') | KeyCode::PageDown => self.nav(|s, h, v| s.page(h, v, true, false)),
            KeyCode::Char('b') | KeyCode::PageUp => self.nav(|s, h, v| s.page(h, v, false, false)),
            KeyCode::Char('g') | KeyCode::Home => self.nav(|s, _, _| s.home()),
            KeyCode::Char('G') | KeyCode::End => self.nav(|s, h, v| s.end(h, v)),
            KeyCode::Char('a') if self.view == View::Jobs => self.cycle_agent(),
            KeyCode::Char('s') if self.view == View::Jobs => {
                self.status = self.status.next();
                self.jobs = Scroll::default();
            }
            KeyCode::Char('n') if self.view == View::Thread => self.jump_key(true, false),
            KeyCode::Char('N') if self.view == View::Thread => self.jump_key(false, false),
            KeyCode::Char('}') if self.view == View::Thread => self.jump_key(true, true),
            KeyCode::Char('{') if self.view == View::Thread => self.jump_key(false, true),
            KeyCode::Char('v') if self.view == View::Thread => {
                self.raw = !self.raw;
                self.say(if self.raw {
                    "원문 보기"
                } else {
                    "정리해서 보기"
                });
            }
            KeyCode::Enter | KeyCode::Right => match self.view {
                View::Jobs => {
                    if let Some(id) = self.selected_job().map(|j| j.id.clone()) {
                        self.open_thread(&id);
                    }
                }
                View::Thread => self.toggle_expand(),
                View::Commits => {
                    let target = layout::repo_for(self)
                        .and_then(|r| r.commits.get(self.commits.sel))
                        .map(|c| c.job.clone());
                    match target {
                        Some(Some(id)) => self.open_thread(&id),
                        Some(None) => self.say("작업 밖 커밋입니다 (orch 기록 없음)"),
                        None => {}
                    }
                }
                View::Help | View::Log => {}
            },
            _ => {}
        }
    }

    pub fn mouse(&mut self, kind: MouseEventKind) {
        let lines = match kind {
            MouseEventKind::ScrollDown => 3,
            MouseEventKind::ScrollUp => -3,
            _ => return,
        };
        if self.view == View::Log {
            let (_, rows) = self.geometry(View::Log);
            if let Some(log) = self.log.as_mut() {
                let h = vec![1; log.lines.len()];
                log.scroll.wheel(&h, rows, lines);
            }
            return;
        }
        self.nav(|s, h, v| s.wheel(h, v, lines));
    }
}

fn initial_app(opts: &Opts, now: i64, width: u16, height: u16) -> Result<App, String> {
    let mut app = App::new(opts, Source::open(opts.demo), now, (width, height));
    match opts.view {
        View::Thread => {
            let id = match &opts.job {
                Some(key) => app.find_job(key).ok_or_else(|| format!("no job '{key}'"))?,
                None => app
                    .selected_job()
                    .map(|j| j.id.clone())
                    .ok_or("no jobs to show")?,
            };
            app.open_thread(&id);
        }
        View::Jobs | View::Commits | View::Help | View::Log => {
            if let Some(key) = &opts.job {
                let id = app.find_job(key).ok_or_else(|| format!("no job '{key}'"))?;
                let at = layout::ordered_jobs(&app)
                    .iter()
                    .position(|j| j.id == id)
                    .unwrap_or(0);
                app.nav(|s, h, v| s.jump(h, v, at));
            }
            app.view = opts.view;
            app.load_repo();
        }
    }
    Ok(app)
}

pub fn frame(
    opts: &Opts,
    now: i64,
    width: u16,
    height: u16,
) -> Result<ratatui::buffer::Buffer, String> {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = initial_app(opts, now, width, height)?;
    let Ok(mut term) = Terminal::new(TestBackend::new(width, height));
    let Ok(_) = term.draw(|f| draw::draw(f, &mut app));
    Ok(term.backend().buffer().clone())
}

pub fn once(opts: &Opts, now: i64, width: u16, height: u16) -> Result<String, String> {
    frame(opts, now, width, height).map(|b| screenshot::to_text(&b))
}

pub fn svg(opts: &Opts, now: i64, width: u16, height: u16, theme: Theme) -> Result<String, String> {
    frame(opts, now, width, height).map(|b| screenshot::to_svg(&b, theme))
}

pub fn run(opts: Opts) -> io::Result<()> {
    let now = chrono::Local::now().timestamp();
    let mut terminal = ratatui::init();
    if opts.mouse {
        ratatui::crossterm::execute!(io::stdout(), EnableMouseCapture)?;
    }
    let size = terminal.size()?;
    let mut app = match initial_app(&opts, now, size.width, size.height) {
        Ok(app) => app,
        Err(e) => {
            if opts.mouse {
                let _ = ratatui::crossterm::execute!(io::stdout(), DisableMouseCapture);
            }
            ratatui::restore();
            return Err(io::Error::new(io::ErrorKind::InvalidInput, e));
        }
    };
    let result = event_loop(&mut terminal, &mut app);
    if opts.mouse {
        let _ = ratatui::crossterm::execute!(io::stdout(), DisableMouseCapture);
    }
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    let started = Instant::now();
    let mut last_reload = Instant::now();
    while !app.quit {
        app.now = chrono::Local::now().timestamp();
        app.tick = (started.elapsed().as_millis() / 100) as usize;
        if last_reload.elapsed() >= Duration::from_secs(1) && matches!(app.source, Source::Live(_))
        {
            app.reload(app.now);
            app.refresh_log();
            last_reload = Instant::now();
        }
        terminal.draw(|f| draw::draw(f, app))?;
        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => app.key(k),
                Event::Mouse(m) => app.mouse(m.kind),
                Event::Resize(w, h) => app.size = (w, h),
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_svg_is_repeatable_in_both_themes() {
        for view in [View::Jobs, View::Thread, View::Commits] {
            let mut options = opts(view);
            options.job = Some("UI 정리".into());
            for theme in [Theme::Light, Theme::Dark] {
                let render = || svg(&options, crate::demo::fixed_now(), 93, 37, theme).unwrap();
                assert_eq!(render(), render());
            }
        }
    }

    const NOW: i64 = 1_764_600_000;

    fn opts(view: View) -> Opts {
        Opts {
            demo: true,
            view,
            job: None,
            mouse: false,
            follow: false,
            here: None,
        }
    }

    const SIZES: [(u16, u16); 8] = [
        (93, 37),
        (83, 55),
        (60, 20),
        (80, 30),
        (120, 40),
        (220, 60),
        (59, 20),
        (93, 8),
    ];

    #[test]
    fn every_view_renders_at_every_size_without_overflow() {
        for view in [View::Jobs, View::Thread, View::Commits, View::Help] {
            for (w, h) in SIZES {
                let buf = frame(&opts(view), NOW, w, h).unwrap();
                let text = screenshot::to_text(&buf);
                for line in text.lines() {
                    assert!(
                        crate::text::width(line) <= w as usize,
                        "{view:?} {w}x{h}: {line}"
                    );
                }
                assert_eq!(text.lines().count(), h as usize);
            }
        }
    }

    #[test]
    fn layout_lines_fit_the_text_width() {
        let mut app = App::new(&opts(View::Jobs), Source::Demo, NOW, (93, 37));
        for width in [56, 76, 89, 216] {
            for job in app.data.jobs.clone() {
                app.open = Some(job.id.clone());
                for view in [View::Jobs, View::Thread, View::Commits] {
                    for b in layout::blocks_for(&app, view, width) {
                        for l in &b.lines {
                            assert!(l.width() <= width, "{view:?} {width}: {l:?}");
                        }
                    }
                }
                for l in layout::preview_lines(&app, &job, width) {
                    assert!(l.width() <= width);
                }
            }
        }
    }

    #[test]
    fn thread_shows_the_whole_chain_from_request_to_report() {
        let o = Opts {
            job: Some("UI 정리".into()),
            ..opts(View::Thread)
        };
        let text = once(&o, NOW, 93, 50).unwrap();
        for needle in [
            "사용자 → claude",
            "claude → codex · ui",
            "codex · ui 작업",
            "codex → claude · ui",
            "근거",
            "▣ ui-done.png",
            "claude 확인",
            "claude → 사용자",
            "개 접힘",
        ] {
            assert!(text.contains(needle), "missing {needle}\n{text}");
        }
    }

    #[test]
    fn jobs_view_pins_running_jobs_and_previews_the_selection() {
        let text = once(&opts(View::Jobs), NOW, 93, 37).unwrap();
        let first_running = text.find("명세 검토").unwrap();
        let first_done = text.find("UI 정리").unwrap();
        assert!(first_running < first_done);
        for needle in ["요청", "지시", "결과", "근거", "확인", "└ review"] {
            assert!(text.contains(needle), "missing {needle}\n{text}");
        }
    }

    #[test]
    fn filters_hide_jobs_and_say_how_many() {
        let mut app = App::new(&opts(View::Jobs), Source::Demo, NOW, (93, 37));
        app.status = StatusFilter::Failed;
        let shown = layout::ordered_jobs(&app).len();
        assert!(shown >= 2);
        assert_eq!(app.hidden() + shown, app.data.jobs.len());
    }

    #[test]
    fn expanding_an_item_keeps_its_header_row_and_esc_returns_to_the_list() {
        let mut app = App::new(&opts(View::Jobs), Source::Demo, NOW, (93, 37));
        let id = app.find_job("UI 정리").unwrap();
        app.open_thread(&id);
        let press = |app: &mut App, c: KeyCode| app.key(KeyEvent::new(c, KeyModifiers::NONE));
        for _ in 0..2 {
            press(&mut app, KeyCode::Char('j'));
        }
        let (width, _) = app.geometry(View::Thread);
        let before = layout::heights(&layout::blocks_for(&app, View::Thread, width));
        let row = app.threads[&id].anchor(&before);
        press(&mut app, KeyCode::Enter);
        let after = layout::heights(&layout::blocks_for(&app, View::Thread, width));
        assert!(after[2] > before[2]);
        assert_eq!(app.threads[&id].anchor(&after), row);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.view, View::Jobs);
    }

    fn press(app: &mut App, c: KeyCode) {
        app.key(KeyEvent::new(c, KeyModifiers::NONE));
    }

    #[test]
    fn slash_search_filters_jobs_by_any_text_and_esc_clears_it() {
        let mut app = App::new(&opts(View::Jobs), Source::Demo, NOW, (93, 37));
        let all = app.data.jobs.len();
        press(&mut app, KeyCode::Char('/'));
        for c in "tab_gap".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(app.typing.as_deref(), Some("tab_gap"));
        press(&mut app, KeyCode::Enter);
        let shown: Vec<String> = layout::ordered_jobs(&app)
            .iter()
            .map(|j| j.name.clone())
            .collect();
        assert_eq!(shown, ["UI 정리"]);
        assert_eq!(app.hidden(), all - 1);
        let text = screenshot::to_text(&{
            let mut term =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(93, 37)).unwrap();
            term.draw(|f| draw::draw(f, &mut app)).unwrap();
            term.backend().buffer().clone()
        });
        assert!(text.contains("찾기 \"tab_gap\""), "{text}");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.view, View::Thread);
        let sel = app.threads[&app.open.clone().unwrap()].sel;
        assert!(
            app.open_job().unwrap().thread[sel].body.contains("tab_gap")
                || app.open_job().unwrap().thread[sel]
                    .steps
                    .iter()
                    .any(|s| s.text.contains("tab_gap"))
        );
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.search, None);
        assert_eq!(layout::ordered_jobs(&app).len(), all);
    }

    #[test]
    fn l_opens_the_worker_log_with_line_numbers_and_esc_returns() {
        let mut empty = App::new(&opts(View::Jobs), Source::Demo, NOW, (93, 37));
        let id = empty.data.jobs[0].id.clone();
        empty.data.jobs[0].thread.clear();
        empty.open_thread(&id);
        press(&mut empty, KeyCode::Char('l'));
        assert_eq!(empty.view, View::Thread);
        let path = std::env::temp_dir().join(format!("synapse-log-{}.log", std::process::id()));
        let body: String = (1..=120).map(|n| format!("line {n}\n")).collect();
        std::fs::write(&path, body).unwrap();
        let mut app = App::new(&opts(View::Jobs), Source::Demo, NOW, (93, 37));
        let id = app.find_job("UI 정리").unwrap();
        let job = app.data.jobs.iter_mut().find(|j| j.id == id).unwrap();
        let work = job
            .thread
            .iter_mut()
            .find(|i| i.kind == crate::model::ItemKind::Work)
            .unwrap();
        work.log = Some(path.display().to_string());
        app.open_thread(&id);
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.view, View::Log);
        assert_eq!(app.log.as_ref().unwrap().lines.len(), 120);
        let text = screenshot::to_text(&{
            let mut term =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(93, 37)).unwrap();
            term.draw(|f| draw::draw(f, &mut app)).unwrap();
            term.backend().buffer().clone()
        });
        assert!(text.contains("120 line 120"), "{text}");
        press(&mut app, KeyCode::Char('g'));
        assert_eq!(app.log.as_ref().unwrap().scroll.top, 0);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.view, View::Thread);
    }
}
