use crate::store;
use std::path::{Path, PathBuf};

fn size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path)
        .map(|d| d.flatten().map(|e| size(&e.path())).sum())
        .unwrap_or(0)
}

fn real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

fn started(dir: &Path) -> Option<i64> {
    let name = dir.file_name()?.to_str()?;
    let stamp = name.get(..15)?;
    if let Ok(t) = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M%S") {
        return t
            .and_local_timezone(chrono::Local)
            .single()
            .map(|t| t.timestamp());
    }
    let modified = std::fs::metadata(dir).ok()?.modified().ok()?;
    Some(
        modified
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs() as i64,
    )
}

pub fn old_jobs(archive: &Path, cutoff: i64) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !real_dir(archive) {
        return out;
    }
    let Ok(projects) = std::fs::read_dir(archive) else {
        return out;
    };
    for p in projects.flatten().map(|e| e.path()).filter(|p| real_dir(p)) {
        let Ok(jobs) = std::fs::read_dir(&p) else {
            continue;
        };
        for j in jobs.flatten().map(|e| e.path()).filter(|p| real_dir(p)) {
            if started(&j).is_some_and(|t| t < cutoff) {
                out.push(j);
            }
        }
    }
    out.sort();
    out
}

pub fn run(days: u64, shots_only: bool, dry: bool) -> i32 {
    let archive = store::home().join("archive");
    let cutoff = chrono::Local::now().timestamp().saturating_sub(
        i64::try_from(days)
            .unwrap_or(i64::MAX)
            .saturating_mul(86_400),
    );
    let targets: Vec<PathBuf> = old_jobs(&archive, cutoff)
        .into_iter()
        .map(|j| if shots_only { j.join("shots") } else { j })
        .filter(|p| real_dir(p))
        .collect();
    let bytes: u64 = targets.iter().map(|p| size(p)).sum();
    let what = if shots_only {
        "사진 폴더"
    } else {
        "작업 archive"
    };
    for t in &targets {
        println!("{} {}", if dry { "지울 것:" } else { "지움:" }, t.display());
        if !dry && std::fs::remove_dir_all(t).is_err() {
            eprintln!("synapse: 지우지 못함: {}", t.display());
        }
    }
    println!(
        "{days}일보다 오래된 {what} {}개 · {:.1}MB{}",
        targets.len(),
        bytes as f64 / 1e6,
        if dry {
            " (--dry-run: 지우지 않았다)"
        } else {
            ""
        }
    );
    println!(
        "기록(journal)은 지우지 않는다. 지운 작업의 지시·결과는 화면에서 \"기록 없음\"으로 보인다."
    );
    0
}

pub fn parse_days(s: &str) -> Option<u64> {
    s.strip_suffix('d')
        .unwrap_or(s)
        .parse()
        .ok()
        .filter(|d| *d > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_job_folders_older_than_the_cutoff_by_their_stamp() {
        let root = std::env::temp_dir().join(format!("synapse-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for j in [
            "p~abc123/20260101-000000-aaaa",
            "p~abc123/20261201-120000-bbbb",
            "q~def456/20250505-101010-cccc",
        ] {
            std::fs::create_dir_all(root.join(j).join("shots")).unwrap();
        }
        let outside = root.with_extension("outside");
        std::fs::create_dir_all(outside.join("20200101-000000-link")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("linked-project")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("p~abc123/20200101-000000-link")).unwrap();
        let cutoff = chrono::NaiveDate::from_ymd_opt(2026, 6, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_local_timezone(chrono::Local)
            .unwrap()
            .timestamp();
        let names: Vec<String> = old_jobs(&root, cutoff)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["20260101-000000-aaaa", "20250505-101010-cccc"]);
        assert_eq!(parse_days("30d"), Some(30));
        assert_eq!(parse_days("7"), Some(7));
        assert_eq!(parse_days("0d"), None);
        std::fs::remove_dir_all(&root).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();
    }
}
