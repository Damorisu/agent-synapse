use crate::store;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Report {
    lines: Vec<String>,
    bad: usize,
}

impl Report {
    fn check(&mut self, ok: bool, what: &str, detail: String) {
        if !ok {
            self.bad += 1;
        }
        self.lines
            .push(format!("{} {what}: {detail}", if ok { "✓" } else { "✗" }));
    }

    fn note(&mut self, what: &str, detail: String) {
        self.lines.push(format!("· {what}: {detail}"));
    }
}

fn which(cmd: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")?
        .to_string_lossy()
        .split(':')
        .map(|d| Path::new(d).join(cmd))
        .find(|p| p.is_file())
}

fn mode(path: &Path) -> Option<u32> {
    std::fs::metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o777)
}

fn home_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

pub fn run() -> i32 {
    let mut r = Report {
        lines: Vec::new(),
        bad: 0,
    };
    let orch = which("orch");
    match &orch {
        Some(p) => {
            let real = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
            let text = std::fs::read_to_string(&real).unwrap_or_default();
            r.check(true, "orch", real.display().to_string());
            r.check(
                text.contains("syn_event"),
                "orch 기록 훅",
                if text.contains("syn_event") {
                    "설치됨".into()
                } else {
                    "없음 (orch/synapse-hook.patch를 적용)".into()
                },
            );
        }
        None => r.check(false, "orch", "PATH에 없음".into()),
    }
    if std::env::var("AGENT_SYNAPSE").is_ok_and(|v| v == "0") {
        r.check(
            false,
            "AGENT_SYNAPSE",
            "0 (이 셸에서는 기록이 꺼져 있음)".into(),
        );
    }
    r.check(
        which("jq").is_some(),
        "jq",
        which("jq")
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "없음 (orch 기록에 필요)".into()),
    );
    let home = store::home();
    r.note("기록 위치", home.display().to_string());
    match mode(&home) {
        Some(m) => r.check(m & 0o077 == 0, "기록 폴더 권한", format!("{m:o}")),
        None => r.check(
            false,
            "기록 폴더",
            "아직 없음 (orch 작업을 한 번 하면 생긴다)".into(),
        ),
    }
    let journal = home.join("journal");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&journal)
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let lines: usize = files
        .iter()
        .map(|f| {
            std::fs::read_to_string(f)
                .map(|t| t.lines().count())
                .unwrap_or(0)
        })
        .sum();
    r.note("기록 파일", format!("{}개 · 이벤트 {lines}개", files.len()));
    let last = files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .flat_map(|t| {
            t.lines()
                .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                .collect::<Vec<_>>()
        })
        .filter_map(|v| Some((v.get("ts")?.as_f64()?, v.get("kind")?.as_str()?.to_string())))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((ts, kind)) = last {
        r.note(
            "마지막 이벤트",
            format!("{kind} ({})", crate::fmt::stamp(ts as i64)),
        );
    }
    let archive = home.join("archive");
    if archive.is_dir() {
        let du = Command::new("du").args(["-sh"]).arg(&archive).output().ok();
        let size = du.map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .next()
                .unwrap_or("?")
                .to_string()
        });
        r.note("archive 크기", size.unwrap_or_else(|| "?".into()));
    }
    let codex = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".codex"));
    r.check(
        codex.join("sessions").is_dir(),
        "codex 세션",
        codex.join("sessions").display().to_string(),
    );
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".claude"));
    r.check(
        claude.join("projects").is_dir(),
        "claude 세션",
        claude.join("projects").display().to_string(),
    );
    let open = std::path::Path::new(".runs/.tab").exists();
    if open {
        r.note("이 폴더", "작업 탭이 열려 있음 (.runs/.tab)".into());
    }
    for l in &r.lines {
        println!("{l}");
    }
    if r.bad == 0 {
        println!("문제 없음");
        0
    } else {
        println!("문제 {}개", r.bad);
        1
    }
}
