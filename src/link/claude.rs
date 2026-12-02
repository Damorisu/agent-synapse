use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Prompt,
    Queued,
    Text,
    Tool,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub ts: f64,
    pub kind: Kind,
    pub text: String,
}

#[derive(Default)]
struct Tail {
    ino: u64,
    offset: u64,
    pending: Vec<u8>,
    seen: HashSet<(String, String)>,
    entries: Vec<Entry>,
}

pub struct Claude {
    root: PathBuf,
    paths: HashMap<String, PathBuf>,
    tails: HashMap<PathBuf, Tail>,
}

fn ts(v: &Value) -> Option<f64> {
    let t = v.get("timestamp")?.as_str()?;
    let d = chrono::DateTime::parse_from_rfc3339(t).ok()?;
    Some(d.timestamp_millis() as f64 / 1000.0)
}

fn is_notice(text: &str) -> bool {
    let t = text.trim_start();
    [
        "<task-notification>",
        "<system-reminder>",
        "<command-",
        "<local-command",
    ]
    .iter()
    .any(|p| t.starts_with(p))
}

fn content_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn parse_line(v: &Value, seen: &mut HashSet<(String, String)>, out: &mut Vec<Entry>) {
    let Some(t) = ts(v) else { return };
    match v.get("type").and_then(Value::as_str) {
        Some("user") => {
            let origin = v.pointer("/origin/kind").and_then(Value::as_str);
            if origin != Some("human") || v.get("isMeta").and_then(Value::as_bool) == Some(true) {
                return;
            }
            let text = content_text(v.pointer("/message/content").unwrap_or(&Value::Null));
            if !text.trim().is_empty() && !is_notice(&text) {
                out.push(Entry {
                    ts: t,
                    kind: Kind::Prompt,
                    text,
                });
            }
        }
        Some("attachment") => {
            if v.pointer("/attachment/type").and_then(Value::as_str) == Some("queued_command")
                && let Some(p) = v.pointer("/attachment/prompt").and_then(Value::as_str)
                && !is_notice(p)
            {
                out.push(Entry {
                    ts: t,
                    kind: Kind::Queued,
                    text: p.to_string(),
                });
            }
        }
        Some("assistant") => {
            let id = v
                .pointer("/message/id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let Some(blocks) = v.pointer("/message/content").and_then(Value::as_array) else {
                return;
            };
            for b in blocks {
                let (kind, text) = match b.get("type").and_then(Value::as_str) {
                    Some("text") => (
                        Kind::Text,
                        b.get("text")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    ),
                    Some("tool_use") => {
                        let name = b.get("name").and_then(Value::as_str).unwrap_or_default();
                        let input = b.get("input").map(Value::to_string).unwrap_or_default();
                        (Kind::Tool, format!("{name} {input}"))
                    }
                    _ => continue,
                };
                if text.trim().is_empty() || !seen.insert((id.to_string(), text.clone())) {
                    continue;
                }
                out.push(Entry { ts: t, kind, text });
            }
        }
        _ => {}
    }
}

fn poll(path: &Path, tail: &mut Tail) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.ino() != tail.ino || meta.len() < tail.offset {
        *tail = Tail {
            ino: meta.ino(),
            ..Tail::default()
        };
    }
    if meta.len() <= tail.offset {
        return;
    }
    let Ok(mut f) = File::open(path) else { return };
    if f.seek(SeekFrom::Start(tail.offset)).is_err() {
        return;
    }
    let mut buf = Vec::new();
    let Ok(n) = f.read_to_end(&mut buf) else {
        return;
    };
    tail.offset += n as u64;
    tail.pending.extend_from_slice(&buf);
    let Some(last) = tail.pending.iter().rposition(|&b| b == b'\n') else {
        return;
    };
    let rest = tail.pending.split_off(last + 1);
    let complete = std::mem::replace(&mut tail.pending, rest);
    for line in complete.split(|&b| b == b'\n') {
        if let Ok(v) = serde_json::from_slice::<Value>(line) {
            parse_line(&v, &mut tail.seen, &mut tail.entries);
        }
    }
    tail.entries.sort_by(|a, b| a.ts.total_cmp(&b.ts));
}

impl Claude {
    pub fn new() -> Self {
        let base = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".claude")
            });
        Claude::at(base.join("projects"))
    }

    pub fn at(root: PathBuf) -> Self {
        Claude {
            root,
            paths: HashMap::new(),
            tails: HashMap::new(),
        }
    }

    fn locate(&mut self, sid: &str) -> Option<PathBuf> {
        if let Some(p) = self.paths.get(sid).filter(|p| p.exists()) {
            return Some(p.clone());
        }
        let name = format!("{sid}.jsonl");
        let hit = std::fs::read_dir(&self.root)
            .ok()?
            .flatten()
            .map(|e| e.path().join(&name))
            .find(|p| p.is_file())?;
        self.paths.insert(sid.to_string(), hit.clone());
        Some(hit)
    }

    pub fn path(&mut self, sid: &str) -> Option<PathBuf> {
        self.locate(sid)
    }

    pub fn home_slug(&mut self, sid: &str) -> Option<String> {
        let path = self.locate(sid)?;
        Some(path.parent()?.file_name()?.to_string_lossy().into_owned())
    }

    pub fn entries(&mut self, sid: &str) -> Option<&[Entry]> {
        let path = self.locate(sid)?;
        let tail = self.tails.entry(path.clone()).or_default();
        poll(&path, tail);
        Some(&tail.entries)
    }
}

pub struct Chain {
    pub request: Option<Entry>,
    pub notes: Vec<Entry>,
    pub checks: Vec<String>,
    pub check_at: Option<f64>,
    pub report: Vec<Entry>,
}

pub struct Span<'a> {
    pub project: &'a str,
    pub home: bool,
    pub since: f64,
    pub first_run: f64,
    pub ended: f64,
    pub until: f64,
    pub outs: &'a [String],
    pub shots: &'a [String],
}

pub fn slug(project: &str) -> String {
    project
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

pub fn chain(entries: &[Entry], span: &Span) -> Chain {
    let request = entries
        .iter()
        .rfind(|e| matches!(e.kind, Kind::Prompt | Kind::Queued) && e.ts <= span.first_run)
        .cloned();
    let after_prompt = request
        .as_ref()
        .map(|r| r.ts)
        .unwrap_or(f64::MIN)
        .max(span.since);
    let next_prompt = entries
        .iter()
        .find(|e| e.kind == Kind::Prompt && e.ts > span.ended)
        .map(|e| e.ts)
        .unwrap_or(f64::MAX);
    let until = span.until.min(next_prompt);
    let notes = entries
        .iter()
        .filter(|e| e.kind == Kind::Text && e.ts > after_prompt && e.ts < span.first_run)
        .cloned()
        .collect();
    let mut read = 0;
    let mut seen = 0;
    let mut check_at = None;
    for e in entries
        .iter()
        .filter(|e| e.kind == Kind::Tool && e.ts >= span.ended && e.ts < until)
    {
        let mentions_project = span.home || e.text.contains(span.project);
        let hit_out = span
            .outs
            .iter()
            .any(|o| e.text.contains(o.as_str()) && (o.starts_with('/') || mentions_project));
        let hit_shot =
            span.shots.iter().any(|s| e.text.contains(s.as_str())) && e.text.starts_with("Read ");
        if hit_out {
            read += 1;
        }
        if hit_shot {
            seen += 1;
        }
        if (hit_out || hit_shot) && check_at.is_none() {
            check_at = Some(e.ts);
        }
    }
    let mut checks = Vec::new();
    if read > 0 {
        checks.push("out.md 읽음".to_string());
    }
    if seen > 0 {
        checks.push(format!("사진 {seen}장 봄"));
    }
    let report = entries
        .iter()
        .filter(|e| e.kind == Kind::Text && e.ts >= span.ended && e.ts < until)
        .cloned()
        .collect();
    Chain {
        request,
        notes,
        checks,
        check_at,
        report,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(ts: &str, body: &str) -> String {
        format!("{{\"timestamp\":\"{ts}\",{body}}}\n")
    }

    fn session() -> String {
        [
            line("2026-12-02T10:00:00Z", r#""type":"user","origin":{"kind":"human"},"message":{"content":"릴리스 만들어"}"#),
            line("2026-12-02T10:00:01Z", r#""type":"user","origin":{"kind":"task-notification"},"message":{"content":"<task-notification>x</task-notification>"}"#),
            line("2026-12-02T10:00:02Z", r#""type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}"#),
            line("2026-12-02T10:00:03Z", r#""type":"assistant","message":{"id":"m1","content":[{"type":"thinking","thinking":"비밀"}]}"#),
            line("2026-12-02T10:00:04Z", r#""type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"codex에게 맡긴다."}]}"#),
            line("2026-12-02T10:00:04Z", r#""type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"codex에게 맡긴다."}]}"#),
            line("2026-12-02T10:05:00Z", r#""type":"assistant","message":{"id":"m2","content":[{"type":"tool_use","name":"Bash","input":{"command":"cat .runs/git.out.md"}}]}"#),
            line("2026-12-02T10:05:01Z", r#""type":"assistant","message":{"id":"m3","content":[{"type":"tool_use","name":"Read","input":{"file_path":"/p/192816-git-done.png"}}]}"#),
            line("2026-12-02T10:05:02Z", r#""type":"attachment","attachment":{"type":"queued_command","prompt":"중간에 한 말"}"#),
            line("2026-12-02T10:06:00Z", r#""type":"assistant","message":{"id":"m4","content":[{"type":"text","text":"릴리스를 만들었습니다."}]}"#),
            line("2026-12-02T10:09:00Z", r#""type":"user","origin":{"kind":"human"},"message":{"content":"다음 일"}"#),
            line("2026-12-02T10:09:30Z", r#""type":"assistant","message":{"id":"m5","content":[{"type":"text","text":"다음 일 답"}]}"#),
        ]
        .concat()
    }

    #[test]
    fn preserves_blocks_with_shared_prefixes_and_long_tool_paths() {
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for suffix in ["first", "second"] {
            let v = serde_json::json!({"timestamp":"2026-12-02T10:00:00Z", "type":"assistant", "message":{"id":"same", "content":[{"type":"text", "text":format!("{}{}", "x".repeat(80), suffix)}]}});
            parse_line(&v, &mut seen, &mut entries);
        }
        assert_eq!(entries.len(), 2);
        let v = serde_json::json!({"timestamp":"2026-12-02T10:00:00Z", "type":"assistant", "message":{"id":"tool", "content":[{"type":"tool_use", "name":"Bash", "input":{"command":format!("{} cat .runs/git.out.md", " ".repeat(2100))}}]}});
        parse_line(&v, &mut seen, &mut entries);
        assert!(entries.last().unwrap().text.contains(".runs/git.out.md"));
    }

    #[test]
    fn keeps_prompts_texts_and_tools_but_not_thinking_notices_or_duplicates() {
        let root = std::env::temp_dir().join(format!("synapse-claude-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("-tmp-proj")).unwrap();
        std::fs::write(root.join("-tmp-proj/abc.jsonl"), session()).unwrap();
        let mut c = Claude::at(root);
        let e = c.entries("abc").unwrap().to_vec();
        let kinds: Vec<Kind> = e.iter().map(|x| x.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Prompt,
                Kind::Text,
                Kind::Tool,
                Kind::Tool,
                Kind::Queued,
                Kind::Text,
                Kind::Prompt,
                Kind::Text
            ]
        );
        assert!(e.iter().all(|x| !x.text.contains("비밀")));
        assert_eq!(e[4].text, "중간에 한 말");
        let t = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp() as f64;
        let outs = vec![".runs/git.out.md".to_string()];
        let shots = vec!["192816-git-done.png".to_string()];
        let c = chain(
            &e,
            &Span {
                project: "/p",
                home: true,
                since: f64::MIN,
                first_run: t("2026-12-02T10:01:00Z"),
                ended: t("2026-12-02T10:04:59Z"),
                until: f64::MAX,
                outs: &outs,
                shots: &shots,
            },
        );
        assert_eq!(c.request.unwrap().text, "릴리스 만들어");
        assert_eq!(c.notes.len(), 1);
        assert_eq!(c.checks, ["out.md 읽음", "사진 1장 봄"]);
        assert_eq!(
            c.report.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            ["릴리스를 만들었습니다."]
        );
    }
}
