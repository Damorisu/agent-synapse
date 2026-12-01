use chrono::{Datelike, Local, TimeZone};

pub fn duration(secs: i64) -> String {
    let s = secs.max(0);
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        _ => format!("{}h{:02}m", s / 3600, s % 3600 / 60),
    }
}

pub fn elapsed(secs: i64) -> String {
    let s = secs.max(0);
    if s < 3600 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    }
}

pub fn seconds(secs: f64) -> String {
    if secs < 60.0 {
        format!("{secs:.1}s")
    } else {
        duration(secs.round() as i64)
    }
}

pub fn tokens(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

fn local(ts: i64) -> chrono::DateTime<Local> {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .unwrap_or_else(|| Local.timestamp_opt(0, 0).unwrap())
}

pub fn day(ts: i64) -> (i32, u32, u32) {
    let t = local(ts);
    (t.year(), t.month(), t.day())
}

pub fn stamp(ts: i64) -> String {
    local(ts).format("%Y%m%d-%H%M%S").to_string()
}

pub fn hm(ts: i64) -> String {
    local(ts).format("%H:%M").to_string()
}

pub fn day_label(ts: i64) -> String {
    const WEEK: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
    let t = local(ts);
    format!(
        "{}월 {}일 {}",
        t.month(),
        t.day(),
        WEEK[t.weekday().num_days_from_monday() as usize]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_switch_units_at_minute_and_hour() {
        assert_eq!(duration(59), "59s");
        assert_eq!(duration(262), "4m22s");
        assert_eq!(duration(3780), "1h03m");
        assert_eq!(elapsed(761), "12:41");
        assert_eq!(elapsed(3723), "1:02:03");
    }

    #[test]
    fn token_counts_use_k_and_m() {
        assert_eq!(tokens(950), "950");
        assert_eq!(tokens(31_500), "31.5k");
        assert_eq!(tokens(1_250_000), "1.2M");
    }
}
