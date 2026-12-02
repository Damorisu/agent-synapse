use crate::fmt;
use crate::model::{Data, ItemKind, Job, StepKind};
use serde_json::{Value, json};
use std::fmt::Write;

pub fn pick<'a>(data: &'a Data, key: &str) -> Option<&'a Job> {
    if key == "last" {
        return data.jobs.iter().max_by_key(|j| j.started);
    }
    data.jobs
        .iter()
        .find(|j| j.id == key || j.name == key || j.runs.iter().any(|r| r.id == key))
}

fn state_text(job: &Job) -> String {
    if job.active() {
        "실행 중".into()
    } else {
        job.state().label()
    }
}

pub fn markdown(job: &Job, now: i64) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# {} › {}\n", job.project, job.name);
    let _ = writeln!(s, "- 작업: `{}`", job.id);
    let _ = writeln!(
        s,
        "- 상태: {} · 실행 {}/{} · {}",
        state_text(job),
        job.done_runs(),
        job.runs.len(),
        fmt::duration(job.duration(now))
    );
    if let Some(stage) = job.stage {
        let _ = writeln!(s, "- 위임 단계: {stage}");
    }
    if !job.commits.is_empty() {
        let _ = writeln!(s, "- 커밋: {}", job.commits.join(" "));
    }
    if let Some(cs) = &job.claude_session {
        let _ = writeln!(s, "- claude 세션: `{cs}`");
    }
    if job.partial {
        let _ = writeln!(s, "- 기록 일부: 시작 기록이 없는 작업");
    }
    for item in &job.thread {
        let time = match item.until {
            Some(u) => format!("{}–{}", fmt::hm(item.at), fmt::hm(u)),
            None => fmt::hm(item.at),
        };
        let _ = writeln!(s, "\n## {time} {} · {}", item.title(), item.tag);
        if let Some(meta) = &item.meta {
            let _ = writeln!(s, "\n_{meta}_");
        }
        if let Some(src) = &item.source {
            let _ = writeln!(s, "\n원본: `{src}`");
        }
        if item.kind != ItemKind::Shot && !item.body.trim().is_empty() {
            let body: Vec<String> = item
                .body
                .trim_end()
                .lines()
                .map(|l| {
                    if l.starts_with('#') {
                        format!("##{l}")
                    } else {
                        l.to_string()
                    }
                })
                .collect();
            let _ = writeln!(s, "\n{}", body.join("\n"));
        }
        if !item.steps.is_empty() {
            s.push('\n');
            for step in &item.steps {
                let secs = step
                    .secs
                    .map(|t| format!(" ({})", fmt::seconds(t)))
                    .unwrap_or_default();
                let line = match (step.kind, step.rc) {
                    (StepKind::Command, Some(0)) => format!("`$ {}` — ✓{secs}", step.text),
                    (StepKind::Command, Some(rc)) => format!("`$ {}` — ✗ {rc}{secs}", step.text),
                    (StepKind::Command, None) => format!("`$ {}` — 실행 중", step.text),
                    (StepKind::Wait, _) => format!("… {}{secs}", step.text),
                    (StepKind::Message, _) => format!("» {}", step.text),
                    (StepKind::File, _) => format!("✎ {}", step.text),
                    (StepKind::Image, _) => format!("▣ {}", step.text),
                    (StepKind::Tool, _) => format!("◇ {}{secs}", step.text),
                };
                let _ = writeln!(s, "- {line}");
            }
        }
        if let Some(e) = &item.evidence {
            let _ = writeln!(s, "\n근거: {e}");
        }
    }
    s
}

pub fn json(data: &Data, now: i64) -> Value {
    let jobs: Vec<Value> = data
        .jobs
        .iter()
        .map(|j| {
            let runs: Vec<Value> = j
                .runs
                .iter()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "role": r.role,
                        "agent": r.agent.name(),
                        "state": r.state.label(),
                        "active": r.state.active(),
                        "rc": r.rc,
                        "started": r.started,
                        "ended": r.ended,
                        "overlap": r.overlap,
                        "archive": r.archive,
                        "codex_session": r.codex_session,
                        "last_step": r.last_step,
                        "tokens": r.tokens,
                    })
                })
                .collect();
            json!({
                "id": j.id,
                "project": j.project,
                "name": j.name,
                "state": state_text(j),
                "active": j.active(),
                "partial": j.partial,
                "started": j.started,
                "ended": j.ended,
                "closed": j.closed,
                "stage": j.stage,
                "claude_session": j.claude_session,
                "commits": j.commits,
                "shots": j.shots,
                "flow": {
                    "instruction": j.flow.instruction,
                    "result": j.flow.result,
                    "evidence": j.flow.evidence,
                },
                "runs": runs,
            })
        })
        .collect();
    json!({ "generated_at": now, "jobs": jobs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_renders_the_demo_chain_and_json_lists_runs() {
        let data = crate::demo::data(1_764_600_000);
        let job = pick(&data, "UI 정리").unwrap();
        let md = markdown(job, 1_764_600_000);
        for needle in [
            "# weather-app › UI 정리",
            "claude → codex · ui · 지시",
            "codex → claude · ui · ✓ rc 0",
            "근거: 커밋 2",
            "- `$ cargo test --release` — ✗ 101",
        ] {
            assert!(md.contains(needle), "missing {needle}\n{md}");
        }
        assert!(pick(&data, "last").is_some_and(|j| j.active()));
        let v = json(&data, 1);
        assert_eq!(v["jobs"].as_array().unwrap().len(), data.jobs.len());
        assert!(v["jobs"][0]["runs"][0]["agent"].is_string());
    }
}
