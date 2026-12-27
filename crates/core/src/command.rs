//! Command templates: splitting them into arguments and filling them in.

/// Splits a command line into arguments, honouring single and double quotes.
///
/// A backslash escapes the next character only before a quote, a space or
/// another backslash, so Windows paths can be typed without doubling theirs.
pub fn split(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let (mut in_arg, mut single, mut double) = (false, false, false);
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if !single => {
                in_arg = true;
                match chars.peek() {
                    Some(&n @ ('"' | '\'' | '\\')) => {
                        // "\\server" keeps both: only a UNC path starts so.
                        if n == '\\' && cur.is_empty() {
                            cur.push('\\');
                        }
                        cur.push(n);
                        chars.next();
                    }
                    Some(' ') if !double => {
                        cur.push(' ');
                        chars.next();
                    }
                    _ => cur.push('\\'),
                }
            }
            '\'' if !double => (single, in_arg) = (!single, true),
            '"' if !single => (double, in_arg) = (!double, true),
            ' ' | '\t' | '\n' if !single && !double => {
                if in_arg {
                    args.push(std::mem::take(&mut cur));
                    in_arg = false;
                }
            }
            _ => {
                cur.push(c);
                in_arg = true;
            }
        }
    }
    if in_arg {
        args.push(cur);
    }
    args
}

/// Writes an argument the way a person would type it, quoted if needed.
pub fn quote(s: &str) -> String {
    if s.is_empty() || s.contains([' ', '\t', '\'', '"']) {
        // Backslashes before the closing quote would escape it.
        let tail = s.len() - s.trim_end_matches('\\').len();
        format!("\"{}{}\"", s.replace('"', "\\\""), "\\".repeat(tail))
    } else {
        s.to_string()
    }
}

/// Fills in a template argument by argument, so values with spaces stay in
/// one piece. Without a `{rom}` in the template, `rom` goes last.
pub fn build(template: &str, rom: &str, expand: impl Fn(&str) -> String) -> Vec<String> {
    let mut found = false;
    let mut args: Vec<String> = split(template)
        .iter()
        .map(|a| {
            found |= a.contains("{rom}");
            expand(a).replace("{rom}", rom)
        })
        .collect();
    if !found {
        args.push(rom.to_string());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> String {
        s.to_string()
    }

    #[test]
    fn builds_commands() {
        assert_eq!(build("-batch -fullscreen -- {rom}", "/g/a b.iso", id), ["-batch", "-fullscreen", "--", "/g/a b.iso"]);
        assert_eq!(build("-f", "/g/x.sfc", id), ["-f", "/g/x.sfc"]);
        assert_eq!(build("-L '/usr/lib/my core.so' --rom={rom}", "/r.sfc", id), ["-L", "/usr/lib/my core.so", "--rom=/r.sfc"]);
    }

    #[test]
    fn splits_quotes_and_backslashes() {
        assert_eq!(split(r#""/opt/My Emu/emu" -f"#), ["/opt/My Emu/emu", "-f"]);
        assert_eq!(split(r"C:\Emus\pcsx2.exe -x"), [r"C:\Emus\pcsx2.exe", "-x"]);
        assert_eq!(split(r#""C:\My Emus\a.exe""#), [r"C:\My Emus\a.exe"]);
        assert_eq!(split(r"\\nas\roms\a.iso"), [r"\\nas\roms\a.iso"]);
        assert_eq!(split(r"/my\ games/x"), ["/my games/x"]);
        assert_eq!(split(r#"a "" b"#), ["a", "", "b"]);
        for s in ["/a b/c", "plain", "it's", "", r"C:\a b\"] {
            assert_eq!(split(&quote(s)), [s]);
        }
    }
}
