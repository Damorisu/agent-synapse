use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct Tail {
    ino: u64,
    head: Vec<u8>,
    offset: u64,
    pending: Vec<u8>,
    events: Vec<Value>,
}

pub struct Journal {
    dir: PathBuf,
    files: HashMap<PathBuf, Tail>,
    pub bad: usize,
}

fn ts(v: &Value) -> f64 {
    v.get("ts").and_then(Value::as_f64).unwrap_or(0.0)
}

impl Journal {
    pub fn new(dir: &Path) -> Self {
        Journal {
            dir: dir.to_path_buf(),
            files: HashMap::new(),
            bad: 0,
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        let mut seen = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|e| e != "jsonl") {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(&path) else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                seen.push(path.clone());
                let tail = self.files.entry(path.clone()).or_default();
                if tail.ino != meta.ino()
                    || meta.len() < tail.offset
                    || !same_head(&path, &tail.head)
                {
                    *tail = Tail {
                        ino: meta.ino(),
                        ..Tail::default()
                    };
                    changed = true;
                }
                if meta.len() > tail.offset {
                    changed |= read_more(&path, tail, &mut self.bad);
                }
            }
        }
        let before = self.files.len();
        self.files.retain(|p, _| seen.contains(p));
        changed || before != self.files.len()
    }

    pub fn events(&self) -> Vec<&Value> {
        let mut all: Vec<&Value> = self.files.values().flat_map(|t| t.events.iter()).collect();
        all.sort_by(|a, b| ts(a).total_cmp(&ts(b)));
        all
    }
}

const HEAD: usize = 64;

fn same_head(path: &Path, head: &[u8]) -> bool {
    if head.is_empty() {
        return true;
    }
    let mut buf = vec![0; head.len()];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut buf))
        .map(|_| buf == head)
        .unwrap_or(false)
}

fn read_more(path: &Path, tail: &mut Tail, bad: &mut usize) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    if f.seek(SeekFrom::Start(tail.offset)).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    let Ok(n) = f.read_to_end(&mut buf) else {
        return false;
    };
    if tail.offset == 0 {
        tail.head = buf[..buf.len().min(HEAD)].to_vec();
    }
    tail.offset += n as u64;
    tail.pending.extend_from_slice(&buf);
    let Some(last) = tail.pending.iter().rposition(|&b| b == b'\n') else {
        return false;
    };
    let rest = tail.pending.split_off(last + 1);
    let complete = std::mem::replace(&mut tail.pending, rest);
    let mut added = false;
    for line in complete.split(|&b| b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice::<Value>(line) {
            Ok(v) if v.get("kind").is_some_and(Value::is_string) => {
                tail.events.push(v);
                added = true;
            }
            _ => *bad += 1,
        }
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("synapse-journal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn append(path: &Path, s: &str) {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        f.write_all(s.as_bytes()).unwrap();
    }

    #[test]
    fn reads_only_new_lines_and_holds_a_partial_line() {
        let d = tmp("partial");
        let f = d.join("2026-12.jsonl");
        append(
            &f,
            "{\"ts\":2,\"kind\":\"b\"}\n{\"ts\":1,\"kind\":\"a\"}\n{\"ts\":3,",
        );
        let mut j = Journal::new(&d);
        assert!(j.poll());
        let kinds: Vec<&str> = j
            .events()
            .iter()
            .map(|e| e["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["a", "b"]);
        assert!(!j.poll());
        append(&f, "\"kind\":\"c\"}\nnot json\n");
        assert!(j.poll());
        assert_eq!(j.events().len(), 3);
        assert_eq!(j.bad, 1);
    }

    #[test]
    fn replaced_or_truncated_files_are_read_again_and_months_merge_by_time() {
        let d = tmp("replace");
        let nov = d.join("2026-11.jsonl");
        let dec = d.join("2026-12.jsonl");
        append(&nov, "{\"ts\":5,\"kind\":\"old\"}\n");
        append(&dec, "{\"ts\":9,\"kind\":\"new\"}\n");
        let mut j = Journal::new(&d);
        j.poll();
        assert_eq!(j.events().len(), 2);
        std::fs::write(&dec, "{\"ts\":1,\"kind\":\"first\"}\n").unwrap();
        assert!(j.poll());
        let kinds: Vec<&str> = j
            .events()
            .iter()
            .map(|e| e["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["first", "old"]);
        std::fs::remove_file(&nov).unwrap();
        assert!(j.poll());
        assert_eq!(j.events().len(), 1);
    }
}
