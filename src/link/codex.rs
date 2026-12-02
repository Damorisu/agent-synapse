use crate::model::{Step, StepKind};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Session {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub steps: Vec<Step>,
    pub tokens: Option<u64>,
    pub done: bool,
}

impl Session {
    pub fn commands(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| s.kind == StepKind::Command)
            .count()
    }

    pub fn failed(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| s.kind == StepKind::Command && s.rc.is_some_and(|rc| rc != 0))
            .count()
    }

    pub fn last(&self) -> Option<String> {
        self.steps.last().map(|s| match s.kind {
            StepKind::Command if s.rc.is_none() => format!("$ {}", s.text),
            StepKind::Command => format!("$ {}", s.text),
            StepKind::Message => s.text.clone(),
            _ => s.text.clone(),
        })
    }
}

pub struct Codex {
    root: PathBuf,
    found: HashMap<String, PathBuf>,
    scanned: bool,
    cache: HashMap<PathBuf, (u64, i64, i64, Session)>,
}

fn command_text(item: &Value) -> String {
    let parts: Vec<&str> = item
        .get("command")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    match parts.iter().position(|p| *p == "-lc" || *p == "-c") {
        Some(i) if i + 1 < parts.len() => parts[i + 1..].join(" "),
        _ => parts.join(" "),
    }
}

fn secs(v: Option<&Value>) -> Option<f64> {
    let v = v?;
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    Some(v.get("secs")?.as_f64()? + v.get("nanos").and_then(Value::as_f64).unwrap_or(0.0) / 1e9)
}

fn one_line(s: &str) -> String {
    s.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default()
        .to_string()
}

fn diff_counts(diff: &str) -> (usize, usize) {
    let mut add = 0;
    let mut del = 0;
    let mut hunk = false;
    for l in diff.lines() {
        if l.starts_with("@@") {
            hunk = true;
        }
        if !hunk && (l.starts_with("+++") || l.starts_with("---")) {
            continue;
        }
        if l.starts_with('+') {
            add += 1;
        } else if l.starts_with('-') {
            del += 1;
        }
    }
    (add, del)
}

fn step(kind: StepKind, text: String, rc: Option<i32>, secs: Option<f64>) -> Step {
    Step {
        kind,
        text,
        rc,
        secs,
    }
}

fn push_wait(steps: &mut Vec<Step>, secs: f64) {
    if let Some(last) = steps.last_mut()
        && last.kind == StepKind::Wait
    {
        let n: usize = last
            .text
            .trim_start_matches("대기 ")
            .trim_end_matches('회')
            .parse()
            .unwrap_or(1);
        last.text = format!("대기 {}회", n + 1);
        last.secs = Some(last.secs.unwrap_or(0.0) + secs);
        return;
    }
    steps.push(step(StepKind::Wait, "대기 1회".into(), Some(0), Some(secs)));
}

fn item_steps(item: &Value, steps: &mut Vec<Step>) {
    let kind = item.get("type").and_then(Value::as_str).unwrap_or_default();
    match kind {
        "CommandExecution" => {
            let text = command_text(item);
            let duration = secs(item.get("duration"));
            if text
                .split_whitespace()
                .collect::<Vec<_>>()
                .as_slice()
                .get(0..2)
                .is_some_and(|p| p[0] == "sleep" && p[1].parse::<f64>().is_ok())
                && text.split_whitespace().count() == 2
                && item.get("exit_code").and_then(Value::as_i64) == Some(0)
            {
                push_wait(steps, duration.unwrap_or(0.0));
                return;
            }
            let rc = item
                .get("exit_code")
                .and_then(Value::as_i64)
                .map(|c| c as i32);
            steps.push(step(StepKind::Command, text, rc.or(Some(0)), duration));
        }
        "AgentMessage" if item.get("phase").and_then(Value::as_str) == Some("commentary") => {
            let text: String = item
                .get("content")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|c| c.get("text").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            let line = one_line(&text);
            if !line.is_empty() {
                steps.push(step(StepKind::Message, line, None, None));
            }
        }
        "FileChange" => {
            if let Some(changes) = item.get("changes").and_then(Value::as_object) {
                for (path, change) in changes {
                    let diff = change
                        .get("unified_diff")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let (a, d) = diff_counts(diff);
                    let verb = match change.get("type").and_then(Value::as_str) {
                        Some("add") => "새 파일 ",
                        Some("delete") => "삭제 ",
                        _ => "",
                    };
                    steps.push(step(
                        StepKind::File,
                        format!("{verb}{path} (+{a} −{d})"),
                        None,
                        None,
                    ));
                }
            }
        }
        "ImageView" => {
            let path = item.get("path").and_then(Value::as_str).unwrap_or("?");
            steps.push(step(StepKind::Image, format!("{path} 봄"), None, None));
        }
        "Extension" => match item.get("kind").and_then(Value::as_str) {
            Some("clock.sleep") => {
                let ms = item
                    .get("durationMs")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                push_wait(steps, ms / 1000.0);
            }
            Some("web.search") => {
                let q = item
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                steps.push(step(StepKind::Tool, format!("웹 검색: {q}"), None, None));
            }
            Some(other) => steps.push(step(StepKind::Tool, other.to_string(), None, None)),
            None => {}
        },
        "McpToolCall" => {
            let server = item.get("server").and_then(Value::as_str).unwrap_or("mcp");
            let tool = item.get("tool").and_then(Value::as_str).unwrap_or("?");
            steps.push(step(
                StepKind::Tool,
                format!("{server}.{tool}"),
                None,
                secs(item.get("duration")),
            ));
        }
        _ => {}
    }
}

fn pending_command(v: &Value) -> Option<(String, String)> {
    let p = v.get("payload")?;
    let kind = p.get("type")?.as_str()?;
    if kind != "custom_tool_call" && kind != "function_call" {
        return None;
    }
    let id = p
        .get("call_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let input = p
        .get("input")
        .or_else(|| p.get("arguments"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let cmd = serde_json::from_str::<Value>(input)
        .ok()
        .and_then(|v| v.get("cmd").and_then(Value::as_str).map(str::to_string))
        .or_else(|| quoted_after(input, "cmd"))?;
    Some((id, cmd))
}

fn quoted_after(text: &str, key: &str) -> Option<String> {
    let start = [format!("{key}:\""), format!("\"{key}\":\"")]
        .iter()
        .filter_map(|k| text.find(k.as_str()).map(|i| i + k.len()))
        .min()?;
    let mut out = String::new();
    let mut chars = text[start..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => out.push(' '),
                other => out.push(other),
            },
            '"' => return Some(out),
            c => out.push(c),
        }
    }
    None
}

pub fn parse(bytes: &[u8]) -> Session {
    let mut s = Session::default();
    let mut pending: Vec<(String, String)> = Vec::new();
    for line in bytes.split(|&b| b == b'\n') {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
        let payload = v.get("payload");
        let ptype = payload
            .and_then(|p| p.get("type"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        match (kind, ptype) {
            ("turn_context", _) => {
                let p = payload.unwrap_or(&Value::Null);
                if s.model.is_none() {
                    s.model = p.get("model").and_then(Value::as_str).map(str::to_string);
                    s.effort = p.get("effort").and_then(Value::as_str).map(str::to_string);
                }
            }
            ("event_msg", "item_completed") => {
                if let Some(item) = payload.and_then(|p| p.get("item")) {
                    item_steps(item, &mut s.steps);
                }
            }
            ("event_msg", "token_count") => {
                if let Some(t) = payload
                    .and_then(|p| p.pointer("/info/total_token_usage/total_tokens"))
                    .and_then(Value::as_u64)
                {
                    s.tokens = Some(t);
                }
            }
            ("event_msg", "task_complete") => s.done = true,
            ("event_msg", "task_started") => s.done = false,
            ("response_item", "custom_tool_call" | "function_call") => {
                if let Some(p) = pending_command(&v) {
                    pending.push(p);
                }
            }
            ("response_item", "custom_tool_call_output" | "function_call_output") => {
                let id = payload
                    .and_then(|p| p.get("call_id"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                pending.retain(|(c, _)| c != id);
            }
            _ => {}
        }
    }
    if !s.done
        && let Some((_, cmd)) = pending.last()
        && !cmd.is_empty()
    {
        s.steps
            .push(step(StepKind::Command, cmd.clone(), None, None));
    }
    s
}

fn read(path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    if path.extension().is_some_and(|e| e == "zst") {
        zstd::decode_all(&bytes[..]).ok()
    } else {
        Some(bytes)
    }
}

fn matches(name: &str, sid: &str) -> bool {
    name.starts_with("rollout-")
        && (name.ends_with(&format!("{sid}.jsonl")) || name.ends_with(&format!("{sid}.jsonl.zst")))
}

impl Codex {
    pub fn new() -> Self {
        let root = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".codex")
            });
        Codex::at(root)
    }

    pub fn at(root: PathBuf) -> Self {
        Codex {
            root,
            found: HashMap::new(),
            scanned: false,
            cache: HashMap::new(),
        }
    }

    fn day_dir(&self, ts: i64) -> PathBuf {
        let (y, m, d) = crate::fmt::day(ts);
        self.root
            .join("sessions")
            .join(format!("{y:04}"))
            .join(format!("{m:02}"))
            .join(format!("{d:02}"))
    }

    fn search(dir: &Path, sid: &str) -> Option<PathBuf> {
        std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| matches(n, sid))
            })
    }

    fn walk(dir: &Path, out: &mut HashMap<String, PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                Codex::walk(&p, out);
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let stem = name.trim_end_matches(".zst").trim_end_matches(".jsonl");
            if name.starts_with("rollout-") && stem.len() >= 36 {
                out.entry(stem[stem.len() - 36..].to_string()).or_insert(p);
            }
        }
    }

    fn locate(&mut self, sid: &str, started: i64) -> Option<PathBuf> {
        if let Some(p) = self.found.get(sid).filter(|p| p.exists()) {
            return Some(p.clone());
        }
        let hit = [0, -86_400, 86_400]
            .iter()
            .find_map(|d| Codex::search(&self.day_dir(started + d), sid))
            .or_else(|| {
                if !self.scanned {
                    let mut all = HashMap::new();
                    Codex::walk(&self.root.join("sessions"), &mut all);
                    Codex::walk(&self.root.join("archived_sessions"), &mut all);
                    self.found.extend(all);
                    self.scanned = true;
                }
                self.found.get(sid).cloned()
            })?;
        self.found.insert(sid.to_string(), hit.clone());
        Some(hit)
    }

    pub fn path(&mut self, sid: &str, started: i64) -> Option<PathBuf> {
        self.locate(sid, started)
    }

    pub fn prefetch(&mut self, wanted: &[(String, i64)]) {
        use std::os::unix::fs::MetadataExt;
        let located: Vec<PathBuf> = wanted
            .iter()
            .filter_map(|(sid, started)| self.locate(sid, *started))
            .collect();
        let stale: Vec<PathBuf> = located
            .into_iter()
            .filter(|p| {
                let Ok(m) = std::fs::metadata(p) else {
                    return false;
                };
                self.cache.get(p).is_none_or(|(len, mtime, nanos, _)| {
                    (*len, *mtime, *nanos) != (m.len(), m.mtime(), m.mtime_nsec())
                })
            })
            .collect();
        if stale.len() < 4 {
            return;
        }
        let workers = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(8);
        let chunk = stale.len().div_ceil(workers);
        let parsed: Vec<(PathBuf, u64, i64, i64, Session)> = std::thread::scope(|s| {
            let handles: Vec<_> = stale
                .chunks(chunk)
                .map(|part| {
                    s.spawn(move || {
                        part.iter()
                            .filter_map(|p| {
                                let m = std::fs::metadata(p).ok()?;
                                let session = parse(&read(p)?);
                                Some((p.clone(), m.len(), m.mtime(), m.mtime_nsec(), session))
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        });
        for (p, len, mtime, nanos, session) in parsed {
            self.cache.insert(p, (len, mtime, nanos, session));
        }
    }

    pub fn session(&mut self, sid: &str, started: i64) -> Option<Session> {
        use std::os::unix::fs::MetadataExt;
        let path = self.locate(sid, started)?;
        let meta = std::fs::metadata(&path).ok()?;
        if let Some((len, mtime, nanos, s)) = self.cache.get(&path)
            && (*len, *mtime, *nanos) == (meta.len(), meta.mtime(), meta.mtime_nsec())
        {
            return Some(s.clone());
        }
        let session = parse(&read(&path)?);
        self.cache.insert(
            path,
            (meta.len(), meta.mtime(), meta.mtime_nsec(), session.clone()),
        );
        Some(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROLLOUT: &str = r#"{"type":"session_meta","payload":{"id":"x","cwd":"/tmp/p","originator":"codex_exec"}}
{"type":"turn_context","payload":{"model":"gpt-test","effort":"low","cwd":"/tmp/p"}}
{"type":"event_msg","payload":{"type":"task_started"}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"UserMessage","content":[{"type":"text","text":"지시"}]}}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","phase":"commentary","content":[{"type":"Text","text":"확인하겠습니다.\n둘째 줄"}]}}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"CommandExecution","command":["/bin/zsh","-lc","cargo test --release"],"exit_code":101,"duration":{"secs":41,"nanos":500000000}}}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"Extension","kind":"clock.sleep","durationMs":60000}}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"Extension","kind":"clock.sleep","durationMs":30000}}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"FileChange","changes":{"/tmp/p/a.rs":{"type":"update","unified_diff":"@@ -1,2 +1,3 @@\n a\n-b\n+c\n+d\n"}}}}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"ImageView","path":"/tmp/p/s.png"}}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":31500}}}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","phase":"final_answer","content":[{"type":"Text","text":"결과는 out.md와 같다"}]}}}
{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"c1","name":"exec","input":"text(await tools.exec_command({cmd:\"gh run watch --exit-status\",\"yield_time_ms\":1000}));\n"}}
"#;

    #[test]
    fn parses_commands_waits_files_images_tokens_and_the_running_call() {
        let s = parse(ROLLOUT.as_bytes());
        assert_eq!(s.model.as_deref(), Some("gpt-test"));
        assert_eq!(s.tokens, Some(31_500));
        let kinds: Vec<StepKind> = s.steps.iter().map(|x| x.kind).collect();
        assert_eq!(
            kinds,
            [
                StepKind::Message,
                StepKind::Command,
                StepKind::Wait,
                StepKind::File,
                StepKind::Image,
                StepKind::Command
            ]
        );
        assert_eq!(s.steps[0].text, "확인하겠습니다.");
        assert_eq!(
            (s.steps[1].text.as_str(), s.steps[1].rc),
            ("cargo test --release", Some(101))
        );
        assert!((s.steps[1].secs.unwrap() - 41.5).abs() < 1e-9);
        assert_eq!(
            (s.steps[2].text.as_str(), s.steps[2].secs),
            ("대기 2회", Some(90.0))
        );
        assert_eq!(s.steps[3].text, "/tmp/p/a.rs (+2 −1)");
        assert_eq!(
            (s.steps[5].text.as_str(), s.steps[5].rc),
            ("gh run watch --exit-status", None)
        );
        assert_eq!((s.commands(), s.failed()), (2, 1));
    }

    #[test]
    fn hides_non_commentary_and_non_command_inputs_and_preserves_sleep_chains() {
        let raw = r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","phase":"analysis","content":[{"text":"hidden"}]}}}
{"type":"response_item","payload":{"type":"function_call","call_id":"x","name":"apply_patch","arguments":"patch body"}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"CommandExecution","command":["sh","-c","sleep 1 && cargo test"],"exit_code":101}}}
"#;
        let session = parse(raw.as_bytes());
        assert_eq!(session.steps.len(), 1);
        assert_eq!(session.steps[0].text, "sleep 1 && cargo test");
        assert_eq!((session.commands(), session.failed()), (1, 1));
        let json = r#"{"type":"response_item","payload":{"type":"function_call","call_id":"y","arguments":"{\"cmd\": \"cargo test\"}"}}"#;
        assert_eq!(parse(json.as_bytes()).steps[0].text, "cargo test");
    }

    #[test]
    fn finished_sessions_have_no_pending_call_and_zst_files_are_found_by_id() {
        let done = format!(
            "{ROLLOUT}{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\"}}}}\n"
        );
        assert_eq!(parse(done.as_bytes()).steps.len(), 5);
        let root = std::env::temp_dir().join(format!("synapse-codex-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("sessions/2026/11/30");
        std::fs::create_dir_all(&dir).unwrap();
        let sid = "01a23645-f323-7ab3-970f-a8f09949883e";
        let z = zstd::encode_all(done.as_bytes(), 3).unwrap();
        std::fs::write(
            dir.join(format!("rollout-2026-11-30T10-00-00-{sid}.jsonl.zst")),
            z,
        )
        .unwrap();
        let mut c = Codex::at(root);
        let s = c.session(sid, 1_000).unwrap();
        assert_eq!(s.tokens, Some(31_500));
        assert!(s.done);
    }
}
