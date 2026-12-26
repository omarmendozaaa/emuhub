//! Numbers in words.

pub fn playtime(seconds: i64) -> String {
    let (h, m) = (seconds / 3600, seconds % 3600 / 60);
    match (h, m) {
        (0, 0) => "menos de 1 min".into(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

pub fn ago(then: i64, now: i64) -> String {
    let (m, h, d) = ((now - then) / 60, (now - then) / 3600, (now - then) / 86400);
    match (d, h, m) {
        (0, 0, ..=0) => "ahora mismo".into(),
        (0, 0, m) => format!("hace {m} min"),
        (0, h, _) => format!("hace {h} h"),
        (1, ..) => "ayer".into(),
        (2..=59, ..) => format!("hace {d} días"),
        (60..=729, ..) => format!("hace {} meses", d / 30),
        _ => format!("hace {} años", d / 365),
    }
}

pub fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6).replace('.', ",")
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!([playtime(20), playtime(600), playtime(7200), playtime(7500)], ["menos de 1 min", "10 min", "2 h", "2 h 5 min"]);
        assert_eq!([ago(100, 130), ago(0, 7200), ago(0, 90000), ago(0, 86400 * 5)], ["ahora mismo", "hace 2 h", "ayer", "hace 5 días"]);
        assert_eq!(megabytes(18_340_000), "18,3 MB");
    }
}
