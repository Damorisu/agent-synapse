use super::layout::{self, Block};
use super::scroll::Scroll;
use super::theme;
use super::{App, View};
use crate::fmt;
use crate::model::RunState;
use crate::text;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block as Panel, BorderType, Paragraph};

pub const PREVIEW_H: usize = 7;

pub fn show_preview(height: usize) -> bool {
    height >= 30
}

fn title(t: impl Into<String>, style: Style) -> Line<'static> {
    Line::from(Span::styled(format!(" {} ", t.into()), style))
}

fn neutral_title(mut line: Line<'static>) -> Line<'static> {
    for span in &mut line.spans {
        if span.style.fg.is_none() {
            span.style.fg = Some(ratatui::style::Color::Reset);
        }
    }
    line
}

fn panel(
    f: &mut Frame,
    area: Rect,
    top: (Line<'static>, Line<'static>),
    bottom: (Line<'static>, Line<'static>),
) -> Rect {
    let w = area.width.saturating_sub(4) as usize;
    let fit = |l: Line<'static>, other: &Line<'static>| -> Line<'static> {
        let room = w.saturating_sub(other.width() + 2);
        if l.width() <= room {
            return l;
        }
        let style = l.spans.first().map(|s| s.style).unwrap_or_default();
        let t: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
        Line::from(Span::styled(
            format!("{} ", text::truncate(&t, room.saturating_sub(1))),
            style,
        ))
    };
    let top = (neutral_title(top.0), neutral_title(top.1));
    let bottom = (neutral_title(bottom.0), neutral_title(bottom.1));
    let (tl, tr) = top;
    let (bl, br) = bottom;
    let tl = fit(tl, &tr);
    let bl = fit(bl, &br);
    let block = Panel::bordered()
        .border_type(BorderType::Rounded)
        .border_style(theme::muted())
        .title_top(tl.left_aligned())
        .title_top(tr.right_aligned())
        .title_bottom(bl.left_aligned())
        .title_bottom(br.right_aligned());
    let inner = block.inner(area);
    f.render_widget(block, area);
    inner
}

fn render_blocks(
    f: &mut Frame,
    inner: Rect,
    border_x: u16,
    blocks: &[Block],
    scroll: &mut Scroll,
    sticky: bool,
) {
    let h = layout::heights(blocks);
    let rows = inner.height as usize;
    scroll.clamp(&h, rows);
    let total: usize = h.iter().sum();
    let mut starts = Vec::with_capacity(h.len());
    let mut acc = 0;
    for x in &h {
        starts.push(acc);
        acc += x;
    }
    let width = inner.width.saturating_sub(2);
    let buf = f.buffer_mut();
    let mut bi = 0;
    for r in 0..rows {
        let li = scroll.top + r;
        if li >= total {
            break;
        }
        while bi + 1 < blocks.len() && starts[bi + 1] <= li {
            bi += 1;
        }
        let b = &blocks[bi];
        let local = li - starts[bi];
        let mut line = &b.lines[local];
        let mut gutter = bi == scroll.sel && local >= b.head && local < b.end;
        let mut color = b.color;
        if sticky && r == 0 {
            let s = &blocks[scroll.sel];
            let at = starts[scroll.sel];
            if at + s.head < scroll.top && at + s.end > scroll.top {
                line = &s.lines[s.head];
                gutter = true;
                color = s.color;
            }
        }
        let y = inner.y + r as u16;
        if gutter {
            buf.set_string(inner.x, y, "▌", Style::new().fg(color));
        }
        buf.set_line(inner.x + 1, y, line, width);
    }
    if total > rows && rows > 0 {
        let thumb = (rows * rows / total).max(1);
        let pos = scroll.top * (rows - thumb) / (total - rows).max(1);
        for t in 0..thumb {
            buf.set_string(border_x, inner.y + (pos + t) as u16, "┃", Style::new());
        }
    }
}

fn position(scroll: &Scroll, n: usize) -> Line<'static> {
    if scroll.new_below > 0 {
        return title(format!("↓ 새 항목 {} · G", scroll.new_below), theme::bold());
    }
    if n == 0 {
        return Line::default();
    }
    title(format!("{}/{n}", scroll.sel.min(n - 1) + 1), theme::muted())
}

fn empty(f: &mut Frame, inner: Rect, lines: &[&str]) {
    let text: Vec<Line> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let style = if i == 0 {
                theme::bold()
            } else {
                theme::muted()
            };
            Line::from(Span::styled(format!(" {l}"), style))
        })
        .collect();
    let area = Rect {
        y: inner.y + inner.height.min(1),
        height: inner.height.saturating_sub(1),
        ..inner
    };
    f.render_widget(Paragraph::new(text), area);
}

fn draw_jobs(f: &mut Frame, app: &mut App, body: Rect) {
    let preview = show_preview(body.height as usize + 1);
    let list_h = if preview {
        body.height - PREVIEW_H as u16
    } else {
        body.height
    };
    let list = Rect {
        height: list_h,
        ..body
    };
    let running = app.data.jobs.iter().filter(|j| j.active()).count();
    let failed = app
        .data
        .jobs
        .iter()
        .filter(|j| j.state().failed() && fmt::day(j.started) == fmt::day(app.now))
        .count();
    let mut right = Vec::new();
    if running > 0 {
        right.push(Span::styled(format!(" ● 실행 중 {running}"), theme::bold()));
    }
    if failed > 0 {
        right.push(Span::styled(
            if right.is_empty() { " " } else { " · " },
            theme::muted(),
        ));
        right.push(Span::styled(
            format!("✗ {failed}"),
            Style::new().fg(theme::FAIL),
        ));
    }
    right.push(Span::styled(
        format!(
            "{}{} ",
            if right.is_empty() { " " } else { " · " },
            fmt::hm(app.now)
        ),
        theme::muted(),
    ));
    let mut filters = Vec::new();
    if let Some(p) = &app.project {
        filters.push(p.clone());
    }
    if let Some(a) = app.agent {
        filters.push(a.name().to_string());
    }
    if app.status != super::StatusFilter::All {
        filters.push(app.status.label().to_string());
    }
    if let Some(q) = &app.search {
        filters.push(format!("찾기 \"{q}\""));
    }
    let mut br = String::new();
    if !filters.is_empty() {
        br = format!("필터 {} · {}개 숨김", filters.join(" · "), app.hidden());
    }
    if app.follow_new {
        br = if br.is_empty() {
            "따라가기 켬".into()
        } else {
            format!("{br} · 따라가기 켬")
        };
    }
    let (width, _) = app.geometry(View::Jobs);
    let blocks = layout::job_blocks(app, width);
    let inner = panel(
        f,
        list,
        (title("synapse · 작업", theme::bold()), Line::from(right)),
        (
            position(&app.jobs, blocks.len()),
            if br.is_empty() {
                Line::default()
            } else {
                title(br, theme::muted())
            },
        ),
    );
    if blocks.is_empty() {
        if app.data.jobs.is_empty() {
            empty(
                f,
                inner,
                &[
                    "아직 기록된 작업이 없습니다.",
                    "orch run으로 워커를 띄우면 여기에 나타납니다 (기록: ~/.agent-synapse).",
                    "화면 미리 보기: synapse --demo",
                ],
            );
        } else {
            empty(
                f,
                inner,
                &[
                    "필터에 맞는 작업이 없습니다.",
                    "p · a · s 로 필터를 바꾸세요.",
                ],
            );
        }
    } else if inner.height > 1 {
        let header = Rect { height: 1, ..inner };
        let header_line = layout::job_header(width);
        f.buffer_mut().set_line(
            header.x + 1,
            header.y,
            &header_line,
            header.width.saturating_sub(2),
        );
        let content = Rect {
            y: inner.y + 1,
            height: inner.height - 1,
            ..inner
        };
        let mut scroll = std::mem::take(&mut app.jobs);
        render_blocks(f, content, list.right() - 1, &blocks, &mut scroll, false);
        app.jobs = scroll;
    }
    if preview {
        let area = Rect {
            y: list.bottom(),
            height: PREVIEW_H as u16,
            ..body
        };
        match app.selected_job().cloned() {
            Some(job) => {
                let inner = panel(
                    f,
                    area,
                    (
                        title(format!("{} › {}", job.project, job.name), theme::bold()),
                        title("Enter 스레드", theme::muted()),
                    ),
                    (Line::default(), Line::default()),
                );
                let lines =
                    layout::preview_lines(app, &job, inner.width.saturating_sub(2) as usize);
                for (i, l) in lines.iter().enumerate().take(inner.height as usize) {
                    f.buffer_mut().set_line(
                        inner.x + 1,
                        inner.y + i as u16,
                        l,
                        inner.width.saturating_sub(2),
                    );
                }
            }
            None => {
                panel(
                    f,
                    area,
                    (title("선택한 작업 없음", theme::muted()), Line::default()),
                    (Line::default(), Line::default()),
                );
            }
        }
    }
}

fn draw_thread(f: &mut Frame, app: &mut App, body: Rect) {
    let Some(job) = app.open_job().cloned() else {
        app.view = View::Jobs;
        return draw_jobs(f, app, body);
    };
    let st = job.state();
    let state = if job.active() {
        "실행 중".to_string()
    } else {
        st.symbol().to_string()
    };
    let mut right = vec![
        Span::styled(
            format!(" {state}"),
            theme::state(if job.active() { RunState::Running } else { st }),
        ),
        Span::styled(
            format!(" {}/{}", job.done_runs(), job.runs.len()),
            theme::plain(),
        ),
        Span::styled(
            format!(" · {}", fmt::duration(job.duration(app.now))),
            theme::plain(),
        ),
    ];
    if job.tokens() > 0 {
        right.push(Span::styled(
            format!(" · {}", fmt::tokens(job.tokens())),
            theme::muted(),
        ));
    }
    right.push(Span::styled(
        format!(" · 커밋 {} ", job.commits.len()),
        theme::plain(),
    ));
    let mut bl = job.id.clone();
    if let Some(s) = job.stage {
        bl = format!("{bl} · 단계 {s}");
    }
    if app.raw {
        bl = format!("{bl} · 원문");
    }
    let (width, _) = app.geometry(View::Thread);
    let blocks = layout::thread_blocks(app, &job, width);
    let mut scroll = app.threads.remove(&job.id).unwrap_or_default();
    let inner = panel(
        f,
        body,
        (
            title(format!("‹ {} › {}", job.project, job.name), theme::bold()),
            Line::from(right),
        ),
        (title(bl, theme::muted()), position(&scroll, blocks.len())),
    );
    render_blocks(f, inner, body.right() - 1, &blocks, &mut scroll, true);
    app.threads.insert(job.id.clone(), scroll);
}

fn draw_commits(f: &mut Frame, app: &mut App, body: Rect) {
    let project = app
        .commit_project()
        .unwrap_or_else(|| "프로젝트 없음".into());
    let status = layout::repo_for(app)
        .map(layout::repo_status)
        .unwrap_or_default();
    let (width, _) = app.geometry(View::Commits);
    let blocks = layout::commit_blocks(app, width);
    let inner = panel(
        f,
        body,
        (
            title(format!("synapse · 커밋 · {project}"), theme::bold()),
            title(status, theme::muted()),
        ),
        (
            position(&app.commits, blocks.len()),
            title("p 프로젝트", theme::muted()),
        ),
    );
    if blocks.is_empty() {
        empty(
            f,
            inner,
            &[
                "이 프로젝트의 커밋 기록이 없습니다.",
                "git 저장소가 아니거나 아직 커밋이 없습니다.",
            ],
        );
        return;
    }
    let mut scroll = std::mem::take(&mut app.commits);
    render_blocks(f, inner, body.right() - 1, &blocks, &mut scroll, false);
    app.commits = scroll;
}

fn draw_help(f: &mut Frame, app: &mut App, body: Rect) {
    let (width, _) = app.geometry(View::Help);
    let blocks = layout::help_blocks(width);
    let inner = panel(
        f,
        body,
        (title("도움말", theme::bold()), Line::default()),
        (Line::default(), Line::default()),
    );
    let mut scroll = Scroll::default();
    render_blocks(f, inner, body.right() - 1, &blocks, &mut scroll, false);
}

fn draw_log(f: &mut Frame, app: &mut App, body: Rect) {
    let (width, _) = app.geometry(View::Log);
    let blocks = layout::log_blocks(app, width);
    let Some(log) = app.log.as_mut() else {
        app.view = View::Thread;
        return;
    };
    let n = log.lines.len();
    let right = if log.follow {
        format!("{n}줄 · 따라가는 중")
    } else {
        format!("{n}줄")
    };
    let inner = panel(
        f,
        body,
        (
            title(log.title.clone(), theme::bold()),
            title(right, theme::muted()),
        ),
        (
            title(log.path.clone(), theme::muted()),
            position(&log.scroll, n),
        ),
    );
    if blocks.is_empty() {
        empty(f, inner, &["로그가 비어 있습니다."]);
        return;
    }
    let mut scroll = std::mem::take(&mut log.scroll);
    render_blocks(f, inner, body.right() - 1, &blocks, &mut scroll, false);
    if let Some(log) = app.log.as_mut() {
        log.scroll = scroll;
    }
}

fn footer_text(app: &App) -> &'static str {
    match app.view {
        View::Jobs => {
            "↑↓ 선택 · Enter 스레드 · / 찾기 · Tab 커밋 · p 프로젝트 · a·s 필터 · ? 도움 · q 종료"
        }
        View::Thread => {
            "j/k 항목 · Space 쪽 · n 주요 · Enter 펼침 · o 원본 · y 경로 · l 로그 · Esc 목록 · ? 도움"
        }
        View::Log => "j/k 줄 · Space 쪽 · g/G 처음·끝 · F 따라가기 · o 열기 · y 경로 · Esc 스레드",
        View::Commits => "↑↓ 선택 · Enter 그 작업 스레드 · Tab 작업 · p 프로젝트 · ? 도움 · q 종료",
        View::Help => "아무 키나 누르면 닫힘 · q 종료",
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    app.size = (area.width, area.height);
    if area.width < 60 || area.height < 10 {
        let msg = text::truncate("창이 좁습니다 (60칸 × 10줄 이상)", area.width as usize);
        f.render_widget(Paragraph::new(msg), area);
        return;
    }
    let body = Rect {
        height: area.height - 1,
        ..area
    };
    let footer = Rect {
        y: area.bottom() - 1,
        height: 1,
        ..area
    };
    match app.view {
        View::Jobs => draw_jobs(f, app, body),
        View::Thread => draw_thread(f, app, body),
        View::Commits => draw_commits(f, app, body),
        View::Help => draw_help(f, app, body),
        View::Log => draw_log(f, app, body),
    }
    let (msg, style) = match (&app.typing, app.flash_text()) {
        (Some(t), _) => (format!("찾기: {t}▏  Enter 적용 · Esc 취소"), theme::bold()),
        (None, Some(m)) => (m.to_string(), theme::bold()),
        (None, None) => (footer_text(app).to_string(), theme::plain()),
    };
    let msg = text::truncate(&msg, area.width as usize);
    f.buffer_mut().set_string(footer.x, footer.y, msg, style);
}

#[cfg(test)]
mod screenshot_tests {
    use super::*;
    use ratatui::style::Color;

    #[test]
    fn title_spans_reset_border_colour() {
        let line = neutral_title(Line::from(vec![
            Span::raw("제목"),
            Span::styled("표식", Style::new().fg(Color::Red)),
        ]));
        assert_eq!(line.spans[0].style.fg, Some(Color::Reset));
        assert_eq!(line.spans[1].style.fg, Some(Color::Red));
    }
}
