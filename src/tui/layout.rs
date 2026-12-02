use super::theme;
use super::{App, View};
use crate::fmt;
use crate::model::{Actor, Item, ItemKind, Job, Repo, RunState, Step, StepKind};
use crate::text::{self, Md};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

pub const BODY_MAX: usize = 88;
pub const FOLD: usize = 6;
pub const STEPS_SHOWN: usize = 5;

pub struct Block {
    pub lines: Vec<Line<'static>>,
    pub head: usize,
    pub end: usize,
    pub color: Color,
}

impl Block {
    fn new(color: Color) -> Self {
        Block {
            lines: Vec::new(),
            head: 0,
            end: 0,
            color,
        }
    }

    fn mark_head(&mut self) {
        self.head = self.lines.len();
    }

    fn finish(mut self, blank: bool) -> Self {
        self.end = self.lines.len();
        if blank {
            self.lines.push(Line::default());
        }
        self
    }
}

pub fn heights(blocks: &[Block]) -> Vec<usize> {
    blocks.iter().map(|b| b.lines.len()).collect()
}

fn span(t: impl Into<String>, s: Style) -> Span<'static> {
    Span::styled(t.into(), s)
}

fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|s| text::width(&s.content)).sum()
}

fn cut(spans: Vec<Span<'static>>, max: usize) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut used = 0;
    for s in spans {
        let w = text::width(&s.content);
        if used + w <= max {
            used += w;
            out.push(s);
            continue;
        }
        let room = max.saturating_sub(used);
        if room > 0 {
            out.push(Span::styled(text::truncate(&s.content, room), s.style));
        }
        break;
    }
    out
}

pub fn lr(left: Vec<Span<'static>>, right: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let rw = spans_width(&right);
    let room = width.saturating_sub(rw + 1);
    if rw == 0 || room < 12 {
        return Line::from(cut(left, width));
    }
    let mut left = cut(left, room);
    let gap = width - spans_width(&left) - rw;
    left.push(Span::raw(" ".repeat(gap)));
    left.extend(right);
    Line::from(left)
}

pub fn rule(label: &str, width: usize) -> Line<'static> {
    let head = format!("── {label} ");
    let fill = width.saturating_sub(text::width(&head));
    Line::from(span(format!("{head}{}", "─".repeat(fill)), theme::muted()))
}

fn spinner(app: &App) -> &'static str {
    theme::SPINNER[app.tick % theme::SPINNER.len()]
}

fn state_symbol(app: &App, s: RunState) -> Span<'static> {
    let sym = if s == RunState::Running {
        spinner(app)
    } else {
        s.symbol()
    };
    span(sym, theme::state(s))
}

pub struct Cols {
    pub time: usize,
    pub title: usize,
    pub runs: usize,
    pub dur: usize,
    pub tok: usize,
}

pub fn job_cols(width: usize) -> Cols {
    let dur = 7;
    let tok = if width >= 70 { 7 } else { 0 };
    let runs = match width {
        86.. => 26,
        76.. => 20,
        _ => 0,
    };
    let time = if width >= 64 { 7 } else { 0 };
    let title = width.saturating_sub(2 + time + runs + dur + tok);
    Cols {
        time,
        title,
        runs,
        dur,
        tok,
    }
}

pub fn job_header(width: usize) -> Line<'static> {
    let c = job_cols(width);
    let mut s = String::from("  ");
    if c.time > 0 {
        s.push_str(&text::pad("시작", c.time));
    }
    s.push_str(&text::pad("작업", c.title));
    if c.runs > 0 {
        s.push_str(&text::pad("실행", c.runs));
    }
    s.push_str(&format!("{:>w$}", "시간", w = c.dur - 2));
    if c.tok > 0 {
        s.push_str(&format!("{:>w$}", "토큰", w = c.tok - 2));
    }
    Line::from(span(s, theme::muted()))
}

fn runs_cell(job: &Job, width: usize) -> String {
    let mut parts: Vec<String> = job
        .runs
        .iter()
        .map(|r| {
            let mark = match r.state {
                RunState::Done | RunState::Running => String::new(),
                other => format!(" {}", other.symbol()),
            };
            format!("{}·{}{mark}", r.role, r.agent.name())
        })
        .collect();
    let overlap = job.runs.iter().any(|r| r.overlap);
    let total = parts.len();
    for shown in (0..=total).rev() {
        let mut visible = parts[..shown].to_vec();
        if shown < total {
            visible.push(format!("+{}", total - shown));
        }
        if overlap {
            visible.push("겹침".into());
        }
        let value = visible.join(" ");
        if text::width(&value) <= width {
            return value;
        }
    }
    parts.clear();
    if overlap {
        "겹침".into()
    } else {
        String::new()
    }
}

fn right_num(s: String, w: usize) -> String {
    if w == 0 {
        return String::new();
    }
    let t = text::truncate(&s, w - 1);
    format!("{}{t}", " ".repeat(w - text::width(&t)))
}

fn job_row(app: &App, job: &Job, width: usize) -> Line<'static> {
    let c = job_cols(width);
    let st = job.state();
    let mut spans = vec![state_symbol(app, st), Span::raw(" ")];
    if c.time > 0 {
        spans.push(span(
            text::pad(&fmt::hm(job.started), c.time),
            theme::plain(),
        ));
    }
    let title = format!("{} › {}", job.project, job.name);
    let title = match (job.partial, job.imported) {
        (true, _) => format!("{title} (기록 일부)"),
        (_, true) => format!("~ {title} (가져옴)"),
        _ => title,
    };
    spans.push(span(text::pad(&title, c.title), theme::bold()));
    if c.runs > 0 {
        spans.push(span(
            text::pad(&runs_cell(job, c.runs), c.runs),
            theme::plain(),
        ));
    }
    let dur = if job.active() {
        fmt::elapsed(job.duration(app.now))
    } else {
        fmt::duration(job.duration(app.now))
    };
    spans.push(span(right_num(dur, c.dur), theme::plain()));
    if c.tok > 0 {
        let tok = match job.tokens() {
            0 => "—".to_string(),
            n => fmt::tokens(n),
        };
        spans.push(span(right_num(tok, c.tok), theme::muted()));
    }
    Line::from(cut(spans, width))
}

pub fn ordered_jobs(app: &App) -> Vec<&Job> {
    let mut jobs: Vec<&Job> = app.data.jobs.iter().filter(|j| app.keep(j)).collect();
    jobs.sort_by_key(|j| (!j.active(), std::cmp::Reverse(j.started)));
    jobs
}

pub fn job_blocks(app: &App, width: usize) -> Vec<Block> {
    let mut out = Vec::new();
    let mut last_day = None;
    for job in ordered_jobs(app) {
        let mut b = Block::new(Color::Reset);
        if !job.active() {
            let d = fmt::day(job.started);
            if last_day != Some(d) {
                b.lines.push(rule(&fmt::day_label(job.started), width));
                last_day = Some(d);
            }
        }
        b.mark_head();
        b.lines.push(job_row(app, job, width));
        if job.active() {
            let indent = 2 + job_cols(width).time;
            for r in &job.runs {
                let step = r.last_step.clone().unwrap_or_else(|| "…".into());
                let line = vec![
                    Span::raw(" ".repeat(indent)),
                    span("└ ", theme::muted()),
                    span(text::pad(&r.role, 9), theme::muted()),
                    span(step, theme::plain()),
                ];
                b.lines.push(Line::from(cut(line, width)));
            }
        }
        out.push(b.finish(false));
    }
    out
}

pub fn job_evidence(job: &Job) -> String {
    let commits = if job.commits.is_empty() {
        "커밋 0".to_string()
    } else {
        format!("커밋 {} ({})", job.commits.len(), job.commits.join(" "))
    };
    match job.commands {
        Some(n) => format!(
            "{commits} · 명령 {n} (실패 {}) · 사진 {}",
            job.failed_commands, job.shots
        ),
        None => format!("{commits} · 사진 {}", job.shots),
    }
}

pub fn preview_lines(app: &App, job: &Job, width: usize) -> Vec<Line<'static>> {
    let missing = || span("기록 없음", theme::muted());
    let who = |s: String| span(text::pad(&s, 14), theme::muted());
    let label = |s: &str| span(format!("{s}  "), theme::bold());
    let st = job.state();
    let first = job.runs.first();
    let agent = first.map(|r| r.agent.name()).unwrap_or("워커");
    let took = first.and_then(|r| r.ended.map(|e| fmt::duration(e - r.started)));
    let result_who = if job.active() {
        format!("{agent} {}", spinner(app))
    } else {
        format!("{agent} {} {}", st.symbol(), took.unwrap_or_default())
    };
    let result = if job.active() {
        let step = first.and_then(|r| r.last_step.clone()).unwrap_or_default();
        span(format!("실행 중 · {step}"), theme::plain())
    } else {
        match job.flow.result.clone().filter(|t| !t.is_empty()) {
            Some(t) => span(t, theme::plain()),
            None if st == RunState::Empty => span("결과 파일이 비어 있음", theme::state(st)),
            None => missing(),
        }
    };
    let evidence = if job.active() {
        span(
            match job.commands {
                Some(n) => format!("지금까지 명령 {n} · 실행 중"),
                None => "실행 중".to_string(),
            },
            theme::plain(),
        )
    } else {
        span(
            job.flow
                .evidence
                .clone()
                .unwrap_or_else(|| job_evidence(job)),
            theme::plain(),
        )
    };
    let unlinked = || span("claude 세션 연결 전", theme::muted());
    let check = match &job.flow.check {
        Some(t) if !t.contains("없음") => span(t.clone(), theme::plain()),
        Some(t) => span(t.clone(), theme::state(RunState::Stale)),
        None if job.active() => span("아직 끝나지 않음", theme::muted()),
        None if !job.flow.linked => unlinked(),
        None => span("확인 기록 없음", theme::state(RunState::Stale)),
    };
    let rows = vec![
        vec![
            label("요청"),
            who("사용자".into()),
            match job.flow.request.clone() {
                Some(t) => span(t, theme::plain()),
                None if !job.flow.linked => unlinked(),
                None => missing(),
            },
        ],
        vec![
            label("지시"),
            who("claude".into()),
            job.flow
                .instruction
                .clone()
                .map(|t| span(t, theme::plain()))
                .unwrap_or_else(missing),
        ],
        vec![label("결과"), who(result_who), result],
        vec![label("근거"), who(String::new()), evidence],
        vec![label("확인"), who("claude".into()), check],
    ];
    rows.into_iter()
        .map(|r| Line::from(cut(r, width)))
        .collect()
}

fn header_left(item: &Item) -> Vec<Span<'static>> {
    match (item.kind, item.from) {
        (ItemKind::Shot, _) => vec![
            span("▣ ", theme::muted()),
            span(item.body.clone(), theme::bold()),
        ],
        (_, Actor::Orch) => vec![
            span("○ ", theme::muted()),
            span(item.title(), theme::bold()),
        ],
        (_, from) => vec![
            span("● ", Style::new().fg(theme::actor(from))),
            span(item.title(), theme::bold()),
        ],
    }
}

fn header_right(app: &App, item: &Item) -> Vec<Span<'static>> {
    let at = fmt::hm(item.at);
    match item.kind {
        ItemKind::Work => match item.until {
            Some(u) => vec![span(format!("{at}–{}", fmt::hm(u)), theme::muted())],
            None => vec![
                span(format!("{at}– "), theme::muted()),
                span(
                    format!(
                        "{} 실행 중 {}",
                        spinner(app),
                        fmt::elapsed(app.now - item.at)
                    ),
                    theme::plain(),
                ),
            ],
        },
        ItemKind::Instruction => vec![
            span(format!("{at} "), theme::muted()),
            span(item.tag.clone(), theme::bold()),
        ],
        ItemKind::Result => {
            let style = if item.failed {
                Style::new().fg(theme::FAIL)
            } else {
                theme::plain()
            };
            vec![
                span(format!("{at} "), theme::muted()),
                span(item.tag.clone(), style),
            ]
        }
        _ => vec![span(at, theme::muted())],
    }
}

fn body_lines(item: &Item, width: usize, expanded: bool, raw: bool) -> Vec<Line<'static>> {
    let room = width.saturating_sub(2);
    let mut lines: Vec<Line<'static>> = Vec::new();
    if raw {
        for l in item.body.lines() {
            for w in text::wrap(l, room) {
                lines.push(Line::from(vec![Span::raw("  "), span(w, theme::plain())]));
            }
        }
        return lines;
    }
    for (kind, t) in text::markdown(&item.body) {
        match kind {
            Md::Blank => lines.push(Line::default()),
            Md::Code => {
                for w in text::wrap(&t, room.saturating_sub(2)) {
                    lines.push(Line::from(vec![
                        Span::raw("  "),
                        span("│ ", theme::muted()),
                        span(w, theme::plain()),
                    ]));
                }
            }
            Md::Heading => {
                for w in text::wrap(&t, room) {
                    lines.push(Line::from(vec![Span::raw("  "), span(w, theme::bold())]));
                }
            }
            Md::Bullet | Md::Plain => {
                let hang = t.len() - t.trim_start().len() + if kind == Md::Bullet { 2 } else { 0 };
                for (n, w) in text::wrap(&t, room).into_iter().enumerate() {
                    let w = if n > 0 && kind == Md::Bullet {
                        format!("{}{}", " ".repeat(hang), w.trim_start())
                    } else {
                        w
                    };
                    lines.push(Line::from(vec![Span::raw("  "), span(w, theme::plain())]));
                }
            }
        }
    }
    if !expanded && lines.len() > FOLD {
        let more = lines.len() - FOLD;
        lines.truncate(FOLD);
        lines.push(Line::from(vec![
            Span::raw("  "),
            span(format!("▸ {more}줄 더"), theme::muted()),
        ]));
    }
    lines
}

fn step_line(app: &App, step: &Step, width: usize) -> Line<'static> {
    let (mark, style) = match step.kind {
        StepKind::Command => ("$ ", theme::plain()),
        StepKind::Wait => ("… ", theme::muted()),
        StepKind::Message => ("» ", theme::plain()),
        StepKind::File => ("✎ ", theme::plain()),
        StepKind::Image => ("▣ ", theme::plain()),
        StepKind::Tool => ("◇ ", theme::plain()),
    };
    let left = vec![
        Span::raw("  "),
        span(mark, theme::muted()),
        span(step.text.clone(), style),
    ];
    let right = match (step.kind, step.rc, step.secs) {
        (StepKind::Command, Some(0), s) => vec![span(
            format!(
                "✓{}",
                s.map(|s| format!(" {}", fmt::seconds(s)))
                    .unwrap_or_default()
            ),
            theme::plain(),
        )],
        (StepKind::Command, Some(rc), s) => vec![
            span(format!("✗ {rc}"), Style::new().fg(theme::FAIL)),
            span(
                s.map(|s| format!(" · {}", fmt::seconds(s)))
                    .unwrap_or_default(),
                theme::muted(),
            ),
        ],
        (StepKind::Command, None, _) => {
            vec![span(format!("{} 실행 중", spinner(app)), theme::plain())]
        }
        (StepKind::Wait | StepKind::Tool, _, Some(s)) => {
            vec![span(fmt::seconds(s), theme::muted())]
        }
        _ => Vec::new(),
    };
    lr(left, right, width)
}

fn fold_line(hidden: usize) -> Line<'static> {
    Line::from(vec![
        Span::raw("  "),
        span(format!("▸ {hidden}개 접힘"), theme::muted()),
    ])
}

fn step_lines(app: &App, steps: &[Step], width: usize, expanded: bool) -> Vec<Line<'static>> {
    let n = steps.len();
    let show = |i: usize| {
        expanded
            || n <= STEPS_SHOWN
            || i + STEPS_SHOWN >= n
            || steps[i].rc.is_some_and(|rc| rc != 0)
    };
    let mut lines = Vec::new();
    let mut hidden = 0;
    for (i, step) in steps.iter().enumerate() {
        if show(i) {
            if hidden > 0 {
                lines.push(fold_line(hidden));
                hidden = 0;
            }
            lines.push(step_line(app, step, width));
        } else {
            hidden += 1;
        }
    }
    if hidden > 0 {
        lines.push(fold_line(hidden));
    }
    lines
}

pub fn item_block(app: &App, item: &Item, width: usize, expanded: bool) -> Block {
    let width = width.min(BODY_MAX + 2);
    let mut b = Block::new(theme::actor(item.from));
    b.mark_head();
    b.lines
        .push(lr(header_left(item), header_right(app, item), width));
    if let Some(meta) = &item.meta {
        for w in text::wrap(meta, width.saturating_sub(2)) {
            b.lines
                .push(Line::from(vec![Span::raw("  "), span(w, theme::muted())]));
        }
    }
    if item.kind != ItemKind::Shot {
        b.lines.extend(body_lines(item, width, expanded, app.raw));
    }
    if !item.steps.is_empty() {
        b.lines
            .extend(step_lines(app, &item.steps, width, expanded));
    }
    if let Some(ev) = &item.evidence {
        let line = vec![
            Span::raw("  "),
            span("근거  ", theme::bold()),
            span(ev.clone(), theme::plain()),
        ];
        for (n, l) in text::wrap(&format!("근거  {ev}"), width.saturating_sub(2))
            .into_iter()
            .enumerate()
        {
            if n == 0 {
                b.lines.push(Line::from(cut(line.clone(), width)));
            } else {
                b.lines
                    .push(Line::from(vec![Span::raw("  "), span(l, theme::plain())]));
            }
        }
    }
    b.finish(true)
}

pub fn thread_blocks(app: &App, job: &Job, width: usize) -> Vec<Block> {
    job.thread
        .iter()
        .enumerate()
        .map(|(i, item)| {
            item_block(
                app,
                item,
                width,
                app.expanded.contains(&(job.id.clone(), i)),
            )
        })
        .collect()
}

pub fn repo_for(app: &App) -> Option<&Repo> {
    let project = app.commit_project();
    app.data
        .repos
        .iter()
        .find(|r| Some(&r.project) == project.as_ref())
}

pub fn repo_status(repo: &Repo) -> String {
    let sync = match (repo.upstream.as_deref(), repo.ahead, repo.behind) {
        (None, _, _) => "원격 없음".to_string(),
        (Some(up), 0, 0) => format!("{up}과 같음"),
        (_, a, b) => match (a, b) {
            (a, 0) => format!("올리지 않은 커밋 {a}"),
            (0, b) => format!("받지 않은 커밋 {b}"),
            (a, b) => format!("올릴 {a} · 받을 {b}"),
        },
    };
    format!("{} · {sync} · 바뀐 파일 {}", repo.branch, repo.dirty)
}

pub fn commit_blocks(app: &App, width: usize) -> Vec<Block> {
    let Some(repo) = repo_for(app) else {
        return Vec::new();
    };
    let by_w = match width {
        86.. => 30,
        72.. => 22,
        _ => 0,
    };
    let diff_w = 13;
    let push_w = 8;
    let subj_w = width.saturating_sub(9 + by_w + diff_w + push_w);
    let mut out = Vec::new();
    let mut last_day = None;
    for c in &repo.commits {
        let mut b = Block::new(Color::Reset);
        let d = fmt::day(c.at);
        if last_day != Some(d) {
            b.lines.push(rule(&fmt::day_label(c.at), width));
            last_day = Some(d);
        }
        b.mark_head();
        let mut spans = vec![
            span(format!("{:<9}", c.hash), theme::muted()),
            span(
                format!("{} ", text::pad(&c.subject, subj_w.saturating_sub(1))),
                theme::plain(),
            ),
        ];
        if by_w > 0 {
            let (t, s) = match &c.by {
                Some(by) => (by.clone(), theme::plain()),
                None if c.recorded => ("작업 밖".to_string(), theme::state(RunState::Stale)),
                None => ("기록 전".to_string(), theme::muted()),
            };
            spans.push(span(text::pad(&t, by_w), s));
        }
        spans.push(span(
            right_num(format!("+{} −{}", c.added, c.removed), diff_w - 1),
            theme::muted(),
        ));
        spans.push(Span::raw(" "));
        spans.push(match (c.pushed, repo.upstream.is_some()) {
            (true, _) => span(right_num("↑ 올림".into(), push_w), theme::plain()),
            (false, true) => span(
                right_num("로컬만".into(), push_w),
                theme::state(RunState::Stale),
            ),
            (false, false) => span(right_num("—".into(), push_w), theme::muted()),
        });
        b.lines.push(Line::from(cut(spans, width)));
        out.push(b.finish(false));
    }
    out
}

pub fn help_blocks(width: usize) -> Vec<Block> {
    let rows: [(&str, &str); 29] = [
        ("", "전체"),
        ("q · Ctrl-C", "종료"),
        ("Esc · ←", "뒤로 (작업 목록에서는 찾기 해제)"),
        ("Tab · Shift-Tab", "작업 ↔ 커밋"),
        (
            "/",
            "찾기: 작업명·지시·결과·대화·명령에서 찾는다 (Enter 적용, Esc 취소)",
        ),
        ("p", "프로젝트 필터: 전체 → 현재 폴더 → 프로젝트들"),
        ("F", "자동 따라가기: 새 작업이 시작되면 그 스레드를 연다"),
        ("r", "다시 읽기"),
        ("?", "도움말 닫기"),
        ("", "작업 목록"),
        ("a · s", "에이전트 · 상태 필터"),
        ("Enter", "스레드 열기 (찾기 중이면 처음 맞는 항목으로)"),
        ("", "이동 (목록·스레드·커밋·로그)"),
        ("j k · ↓ ↑", "다음·이전 항목 (긴 항목은 줄 단위)"),
        ("Space · b", "다음·이전 쪽"),
        ("Ctrl-d · Ctrl-u", "반 쪽"),
        ("g · G", "처음 · 끝 (끝에서는 새 항목을 따라감)"),
        ("휠", "3줄씩 (--no-mouse로 끔, Shift+끌기로 글자 선택)"),
        ("", "스레드"),
        ("n · N", "다음·이전 주요 항목 (지시·결과·실패·사진·보고)"),
        ("{ · }", "이전·다음 실행의 지시"),
        ("Enter", "펼치기·접기 (머리 줄은 제자리)"),
        ("v", "원문 보기 (Markdown을 바꾸지 않음)"),
        ("o · y", "선택 항목의 원본 열기 · 경로 복사"),
        ("Y", "스레드 전체를 Markdown으로 복사"),
        ("l", "워커 로그 보기"),
        ("", "로그"),
        ("F · o · y", "끝 따라가기 · 원본 열기 · 경로 복사"),
        ("Esc · l", "스레드로 돌아가기"),
    ];
    rows.iter()
        .map(|(k, v)| {
            let mut b = Block::new(Color::Reset);
            let line = if k.is_empty() {
                Line::from(span(v.to_string(), theme::bold()))
            } else {
                Line::from(cut(
                    vec![
                        span(text::pad(&format!("  {k}"), 20), theme::muted()),
                        span(v.to_string(), theme::plain()),
                    ],
                    width,
                ))
            };
            b.lines.push(line);
            b.finish(false)
        })
        .collect()
}

pub fn log_blocks(app: &App, width: usize) -> Vec<Block> {
    let Some(log) = &app.log else {
        return Vec::new();
    };
    let digits = log.lines.len().to_string().len().max(3);
    log.lines
        .iter()
        .enumerate()
        .map(|(n, l)| {
            let mut b = Block::new(Color::Reset);
            let num = span(format!("{:>digits$} ", n + 1), theme::muted());
            b.lines.push(Line::from(cut(
                vec![num, span(l.replace('\t', "    "), theme::plain())],
                width,
            )));
            b.finish(false)
        })
        .collect()
}

pub fn blocks_for(app: &App, view: View, width: usize) -> Vec<Block> {
    match view {
        View::Jobs => job_blocks(app, width),
        View::Thread => app
            .open_job()
            .map(|j| thread_blocks(app, j, width))
            .unwrap_or_default(),
        View::Commits => commit_blocks(app, width),
        View::Help => help_blocks(width),
        View::Log => log_blocks(app, width),
    }
}

#[cfg(test)]
mod screenshot_tests {
    use super::*;

    #[test]
    fn runs_are_whole_and_overlap_survives() {
        let data = crate::demo::data(1_796_132_400);
        for job in &data.jobs {
            for width in [10, 20, 26, 40] {
                let cell = runs_cell(job, width);
                assert!(text::width(&cell) <= width);
                if job.runs.iter().any(|r| r.overlap) {
                    assert!(cell.contains("겹침"));
                }
                for word in cell.split_whitespace().filter(|s| s.contains('·')) {
                    assert!(
                        job.runs
                            .iter()
                            .any(|r| word == format!("{}·{}", r.role, r.agent.name()))
                    );
                }
            }
        }
    }
}
