use crate::model::{Actor, RunState};
use ratatui::style::{Color, Modifier, Style};

const fn rgb(h: u32) -> Color {
    Color::Rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

pub const CLAUDE: Color = rgb(0xe76624);
pub const CODEX: Color = rgb(0x338ced);
pub const AGY: Color = rgb(0x00a888);
pub const MUTED: Color = rgb(0x666666);
pub const FAIL: Color = rgb(0xdc3c3d);
pub const WARN: Color = rgb(0xb7791f);

pub const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn actor(a: Actor) -> Color {
    match a {
        Actor::Claude => CLAUDE,
        Actor::Codex => CODEX,
        Actor::Agy => AGY,
        Actor::User | Actor::Orch => Color::Reset,
    }
}

pub fn muted() -> Style {
    Style::new().fg(MUTED)
}

pub fn bold() -> Style {
    Style::new().add_modifier(Modifier::BOLD)
}

pub fn plain() -> Style {
    Style::new()
}

pub fn state(s: RunState) -> Style {
    match s {
        RunState::Failed(_) => Style::new().fg(FAIL),
        RunState::Empty | RunState::Stale => Style::new().fg(WARN),
        RunState::Stopped | RunState::Waiting => muted(),
        RunState::Done | RunState::Running => plain(),
    }
}
