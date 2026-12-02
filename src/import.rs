use crate::store;
use crate::text;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub const FILE: &str = "import.jsonl";
pub const ROLE: &str = "worker";

#[derive(Debug, Default)]
pub struct Found {
    pub id: String,
    pub cwd: String,
    pub started: f64,
    pub ended: f64,
    pub done: bool,
    pub instruction: String,
    pub result: String,
}

fn ts(v: &Value) -> Option<f64> {
    let t = v.get("timestamp")?.as_str()?;
    Some(
        chrono::DateTime::parse_from_rfc3339(t)
            .ok()?
            .timestamp_millis() as f64
            / 1000.0,
    )
}

fn message(item: &Value) -> String {
    item.get("content")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|c| c.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

pub fn scan(bytes: &[u8]) -> Option<Found> {
    let mut lines = bytes
        .split(|&b| b == b'\n')
        .filter_map(|l| serde_json::from_slice::<Value>(l).ok());
    let meta = lines.next()?;
    let p = meta.get("payload")?;
    if meta.get("type")?.as_str()? != "session_meta"
        || p.get("originator")?.as_str()? != "codex_exec"
    {
        return None;
    }
    let id = p.get("id")?.as_str()?;
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let mut f = Found {
        id: id.to_string(),
        cwd: p.get("cwd")?.as_str()?.to_string(),
        started: ts(&meta)?,
        ..Found::default()
    };
    f.ended = f.started;
    let mut last_message = String::new();
    for v in lines {
        if let Some(t) = ts(&v) {
            f.ended = f.ended.max(t);
        }
        if v.get("type").and_then(Value::as_str) != Some("event_msg") {
            continue;
        }
        let payload = &v["payload"];
        match payload.get("type").and_then(Value::as_str) {
            Some("task_complete") => f.done = true,
            Some("item_completed") => {
                let item = &payload["item"];
                match item.get("type").and_then(Value::as_str) {
                    Some("UserMessage") if f.instruction.is_empty() => {
                        f.instruction = message(item)
                    }
                    Some("AgentMessage") => {
                        let text = message(item);
                        if item.get("phase").and_then(Value::as_str) == Some("final_answer") {
                            f.result = text;
                        } else {
                            last_message = text;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if f.result.is_empty() {
        f.result = last_message;
    }
    Some(f)
}

fn rollouts(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rollouts(&p, out);
        } else if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.starts_with("rollout-") && (n.ends_with(".jsonl") || n.ends_with(".jsonl.zst"))
        }) {
            out.push(p);
        }
    }
}

fn read(path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    if path.extension().is_some_and(|e| e == "zst") {
        zstd::decode_all(&bytes[..]).ok()
    } else {
        Some(bytes)
    }
}

fn recorded(home: &Path) -> HashSet<String> {
    let mut ids = HashSet::new();
    let Ok(entries) = std::fs::read_dir(home.join("journal")) else {
        return ids;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.file_name().is_some_and(|n| n == FILE) || p.extension().is_none_or(|x| x != "jsonl") {
            continue;
        }
        for line in std::fs::read_to_string(&p).unwrap_or_default().lines() {
            if let Ok(v) = serde_json::from_str::<Value>(line)
                && let Some(id) = v.get("codex_session").and_then(Value::as_str)
            {
                ids.insert(id.to_string());
            }
        }
    }
    ids
}

pub fn events(f: &Found, archive: &Path) -> Vec<Value> {
    let job = format!("import-{}", f.id);
    let run = format!("{job}.{ROLE}.1");
    let name = text::truncate(&text::first_line(&f.instruction), 60);
    let name = if name.is_empty() {
        "가져온 codex 작업".to_string()
    } else {
        name
    };
    let base = |ts: f64, kind: &str| json!({"v": 1, "ts": ts, "kind": kind, "project": f.cwd, "job": job, "claude_session": null, "source": "import"});
    let with = |mut v: Value, extra: Value| {
        if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) {
            o.extend(e.clone());
        }
        v
    };
    let archive = archive.display().to_string();
    let mut out = vec![
        with(base(f.started, "job_open"), json!({"job_name": name})),
        with(
            base(f.started, "run_start"),
            json!({"run": run, "role": ROLE, "agent": "codex", "job_name": name, "attempt": 1, "archive": archive, "in_bytes": f.instruction.len(), "images": 0, "git": null}),
        ),
        with(
            base(f.started, "exec_begin"),
            json!({"run": run, "role": ROLE, "agent": "codex"}),
        ),
    ];
    if f.done {
        out.push(with(base(f.ended, "exec_end"), json!({"run": run, "role": ROLE, "agent": "codex", "rc": 0, "secs": (f.ended - f.started) as i64, "out_bytes": f.result.len(), "log_bytes": 0, "codex_session": f.id, "archive": archive, "git": null})));
    }
    out.push(with(base(f.ended, "job_close"), json!({"kept": false})));
    out
}

pub fn run(dry: bool) -> i32 {
    let home = store::home();
    let codex = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".codex")
        });
    let mut files = Vec::new();
    rollouts(&codex.join("sessions"), &mut files);
    rollouts(&codex.join("archived_sessions"), &mut files);
    let live = recorded(&home);
    let (mut found, mut skipped_live, mut other) = (Vec::new(), 0, 0);
    let mut seen = HashSet::new();
    for path in &files {
        match read(path).and_then(|b| scan(&b)) {
            Some(f) if live.contains(&f.id) => skipped_live += 1,
            Some(f) if seen.insert(f.id.clone()) => found.push(f),
            Some(_) => {}
            None => other += 1,
        }
    }
    found.sort_by(|a, b| a.started.total_cmp(&b.started));
    println!(
        "codex exec 세션 {}개를 찾았다 (이미 기록됨 {skipped_live}개, codex exec가 아닌 세션 {other}개는 건너뜀)",
        found.len()
    );
    if dry {
        for f in found.iter().rev().take(5) {
            println!(
                "  {} {} · {}",
                crate::fmt::stamp(f.started as i64),
                f.cwd,
                text::truncate(&text::first_line(&f.instruction), 50)
            );
        }
        println!("--dry-run: 아무것도 쓰지 않았다");
        return 0;
    }
    let mut lines = Vec::new();
    let private_dir = |p: &Path| -> bool {
        use std::os::unix::fs::PermissionsExt;
        if !home.exists()
            && std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&home)
                .is_err()
        {
            return false;
        }
        let mut dir = home.clone();
        let Ok(relative) = p.strip_prefix(&home) else {
            return false;
        };
        for part in relative.components() {
            dir.push(part);
            if !dir.exists() && std::fs::DirBuilder::new().mode(0o700).create(&dir).is_err() {
                return false;
            }
            if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
                return false;
            }
        }
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700)).is_ok()
    };
    let private_file = |p: &Path, body: &[u8]| {
        let tmp = p.with_extension(format!("tmp-{}", std::process::id()));
        let result = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .and_then(|mut w| w.write_all(body))
            .and_then(|_| std::fs::rename(&tmp, p));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    };
    if !private_dir(&home)
        || !private_dir(&home.join("archive").join("imported"))
        || !private_dir(&home.join("journal"))
    {
        eprintln!("synapse: 안전한 기록 폴더를 만들지 못했다");
        return 1;
    }
    for f in &found {
        let dir = home.join("archive").join("imported").join(&f.id);
        if !private_dir(&dir) {
            return 1;
        }
        let input = private_file(
            &dir.join(format!("{ROLE}.1.in.md")),
            f.instruction.as_bytes(),
        );
        let output = private_file(&dir.join(format!("{ROLE}.1.out.md")), f.result.as_bytes());
        if input.is_err() || output.is_err() {
            eprintln!("synapse: 가져온 본문을 쓰지 못했다");
            return 1;
        }
        lines.extend(events(f, &dir));
    }
    let journal = home.join("journal");
    let tmp = journal.join(format!(".{FILE}.tmp-{}", std::process::id()));
    let ok = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut w| {
            for l in &lines {
                writeln!(w, "{l}")?;
            }
            Ok(())
        })
        .and_then(|_| std::fs::rename(&tmp, journal.join(FILE)));
    match ok {
        Ok(()) => {
            println!(
                "{}개를 {}에 썼다 (다시 실행하면 새로 만든다)",
                found.len(),
                journal.join(FILE).display()
            );
            0
        }
        Err(e) => {
            eprintln!("synapse: 가져오기 기록을 쓰지 못했다: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROLLOUT: &str = concat!(
        "{\"timestamp\":\"2026-11-30T10:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"S1\",\"cwd\":\"/tmp/p\",\"originator\":\"codex_exec\",\"creator_user_id\":\"secret\"}}\n",
        "{\"timestamp\":\"2026-11-30T10:00:01Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"UserMessage\",\"content\":[{\"type\":\"text\",\"text\":\"# 릴리스\\n본문\"}]}}}\n",
        "{\"timestamp\":\"2026-11-30T10:01:00Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"AgentMessage\",\"phase\":\"commentary\",\"content\":[{\"type\":\"Text\",\"text\":\"진행\"}]}}}\n",
        "{\"timestamp\":\"2026-11-30T10:02:00Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"AgentMessage\",\"phase\":\"final_answer\",\"content\":[{\"type\":\"Text\",\"text\":\"끝냈다\"}]}}}\n",
        "{\"timestamp\":\"2026-11-30T10:02:01Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\n",
    );

    #[test]
    fn scans_codex_exec_sessions_only_and_builds_closed_jobs() {
        for id in ["../escape", "/tmp/escape", "..", ""] {
            assert!(scan(ROLLOUT.replace("S1", id).as_bytes()).is_none());
        }
        let f = scan(ROLLOUT.as_bytes()).unwrap();
        assert_eq!(
            (f.id.as_str(), f.cwd.as_str(), f.done),
            ("S1", "/tmp/p", true)
        );
        assert_eq!(
            (f.instruction.as_str(), f.result.as_str()),
            ("# 릴리스\n본문", "끝냈다")
        );
        assert!((f.ended - f.started - 121.0).abs() < 1e-6);
        assert!(scan(ROLLOUT.replace("codex_exec", "codex_vscode").as_bytes()).is_none());
        let ev = events(&f, Path::new("/a/S1"));
        let kinds: Vec<&str> = ev.iter().map(|e| e["kind"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            [
                "job_open",
                "run_start",
                "exec_begin",
                "exec_end",
                "job_close"
            ]
        );
        assert_eq!(ev[0]["job_name"], "릴리스");
        assert_eq!(ev[3]["codex_session"], "S1");
        assert!(
            ev.iter()
                .all(|e| e["source"] == "import" && !e.to_string().contains("secret"))
        );
    }
}
