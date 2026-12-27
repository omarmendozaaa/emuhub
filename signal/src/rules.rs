//! What each address means and who may open rooms.

#[derive(Debug, PartialEq)]
pub enum Route<'a> {
    Home,
    Invite(&'a str),
    BadInvite,
    Room(&'a str),
    BadRoom,
    Unknown,
}

pub fn route(path: &str) -> Route<'_> {
    if path == "/" {
        return Route::Home;
    }
    let one = |s: &str| !s.is_empty() && !s.contains('/');
    if let Some(t) = path.strip_prefix("/j/").map(|t| t.strip_suffix('/').unwrap_or(t)).filter(|t| one(t)) {
        let ok = (10..=600).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        return if ok { Route::Invite(t) } else { Route::BadInvite };
    }
    match path.strip_prefix("/v1/rooms/").filter(|k| one(k)) {
        Some(k) if k.len() == 32 && k.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) => Route::Room(k),
        Some(_) => Route::BadRoom,
        None => Route::Unknown,
    }
}

/// Compares the key without its timing telling how much of it was right.
pub fn same_key(given: &str, expected: &str) -> bool {
    let (a, b) = (given.as_bytes(), expected.as_bytes());
    a.len() == b.len() && std::hint::black_box(a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y))) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let key = "0123456789abcdef0123456789abcdef";
        let room = format!("/v1/rooms/{key}");
        assert_eq!(route("/"), Route::Home);
        assert_eq!(route(&room), Route::Room(key));
        assert_eq!(route("/v1/rooms/ABC"), Route::BadRoom);
        assert_eq!(route("/v1/rooms/a/b"), Route::Unknown);
        assert_eq!(route("/j/abcDEF_-0123/"), Route::Invite("abcDEF_-0123"));
        assert_eq!(route("/j/corto"), Route::BadInvite);
        assert_eq!(route("/j/con%22comillas%22"), Route::BadInvite);
        assert_eq!(route("/otra"), Route::Unknown);
    }

    #[test]
    fn keys() {
        assert!(same_key("abc", "abc") && !same_key("abd", "abc") && !same_key("ab", "abc") && !same_key("", "abc"));
    }
}
