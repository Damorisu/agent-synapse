use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub fn width(s: &str) -> usize {
    s.width()
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    for ch in s.chars() {
        out.push(ch);
        if out.width() > max - 1 {
            out.pop();
            break;
        }
    }
    out.push('…');
    out
}

pub fn pad(s: &str, w: usize) -> String {
    let t = truncate(s, w);
    let fill = w.saturating_sub(t.width());
    format!("{t}{}", " ".repeat(fill))
}

pub fn wrap(s: &str, max: usize) -> Vec<String> {
    let indent = s.len() - s.trim_start_matches(' ').len();
    let indent = if indent * 2 >= max { 0 } else { indent };
    let lead = " ".repeat(indent);
    let room = max.saturating_sub(indent).max(1);
    let mut out = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for word in s.trim_start_matches(' ').split(' ') {
        let w = word.width();
        if used > 0 && used + 1 + w <= room {
            line.push(' ');
            line.push_str(word);
            used += 1 + w;
            continue;
        }
        if used > 0 {
            out.push(std::mem::take(&mut line));
            used = 0;
        }
        if w <= room {
            line.push_str(word);
            used = w;
            continue;
        }
        for ch in word.chars() {
            let cw = ch.width().unwrap_or(0);
            if used + cw > room {
                out.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(ch);
            used += cw;
        }
    }
    out.push(line);
    out.into_iter().map(|l| format!("{lead}{l}")).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Md {
    Heading,
    Bullet,
    Code,
    Plain,
    Blank,
}

pub fn markdown(body: &str) -> Vec<(Md, String)> {
    let mut out = Vec::new();
    let mut code = false;
    for raw in body.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            out.push((Md::Code, raw.to_string()));
            continue;
        }
        if trimmed.is_empty() {
            out.push((Md::Blank, String::new()));
            continue;
        }
        let hashes = trimmed.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            out.push((Md::Heading, trimmed[hashes..].trim().to_string()));
            continue;
        }
        let indent = raw.len() - trimmed.len();
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            out.push((Md::Bullet, format!("{}• {rest}", " ".repeat(indent))));
            continue;
        }
        out.push((Md::Plain, raw.trim_end().to_string()));
    }
    while out.last().is_some_and(|(k, _)| *k == Md::Blank) {
        out.pop();
    }
    out
}

pub fn first_line(body: &str) -> String {
    markdown(body)
        .into_iter()
        .find(|(k, _)| *k != Md::Blank)
        .map(|(_, t)| t.trim().to_string())
        .unwrap_or_default()
}

pub fn one_line(body: &str) -> String {
    markdown(body)
        .into_iter()
        .filter(|(k, _)| *k != Md::Blank && *k != Md::Code)
        .map(|(_, t)| t.trim().trim_start_matches("• ").to_string())
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_counts_hangul_as_two_cells_and_never_exceeds_width() {
        let text =
            "사용자가 \"릴리스 만들어\"라고 직접 요청했다. AGENTS.md 형상관리 규칙을 따른다.";
        for max in [10, 17, 24, 40, 88] {
            for line in wrap(text, max) {
                assert!(width(&line) <= max, "{max}: {line}");
            }
        }
        assert_eq!(wrap("가나다라", 4), vec!["가나", "다라"]);
    }

    #[test]
    fn wrap_keeps_hanging_indent_and_breaks_long_words() {
        let lines = wrap("  • /Users/me/projects/a-very-long-path/file.rs", 20);
        assert!(lines.iter().all(|l| l.starts_with("  ")));
        assert!(lines.iter().all(|l| width(l) <= 20));
        assert!(lines.len() > 2);
    }

    #[test]
    fn truncate_counts_variation_sequences_as_a_whole() {
        let value = "\u{2764}\u{fe0f} long text";
        for size in 0..8 {
            assert!(width(&truncate(value, size)) <= size);
        }
    }

    #[test]
    fn truncate_adds_ellipsis_within_width() {
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate("가나다", 4), "가…");
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(width(&pad("가나다", 5)), 5);
    }

    #[test]
    fn markdown_maps_headings_bullets_and_code() {
        let md = markdown("# 제목\n\n- 하나\n  * 둘\n```\nlet x = 1;\n```\n본문\n\n");
        assert_eq!(md[0], (Md::Heading, "제목".into()));
        assert_eq!(md[1].0, Md::Blank);
        assert_eq!(md[2], (Md::Bullet, "• 하나".into()));
        assert_eq!(md[3], (Md::Bullet, "  • 둘".into()));
        assert_eq!(md[4], (Md::Code, "let x = 1;".into()));
        assert_eq!(md[5], (Md::Plain, "본문".into()));
        assert_eq!(md.len(), 6);
        assert_eq!(first_line("\n# 제목\n본문"), "제목");
        assert_eq!(one_line("# 제목\n- 하나\n본문"), "제목 · 하나 · 본문");
    }
}
