//! Small edits to emulators' INI files that leave every other line alone.

fn header(line: &str) -> Option<&str> {
    let t = line.trim();
    t.starts_with('[').then_some(t)
}

fn append(ini: &str, block: &str) -> String {
    let head = ini.trim_end_matches(['\r', '\n']);
    let sep = if head.is_empty() { "" } else { "\n\n" };
    format!("{head}{sep}{block}\n")
}

/// Sets a key, adding it or its section if missing.
pub fn set(ini: &str, section: &str, key: &str, value: &str) -> String {
    let entry = format!("{key} = {value}");
    let wanted = format!("[{section}]");
    let mut lines: Vec<String> = ini.split('\n').map(String::from).collect();
    let (mut inside, mut at) = (false, None);
    for (i, line) in lines.iter_mut().enumerate() {
        if let Some(h) = header(line) {
            inside = h == wanted;
            if inside && at.is_none() {
                at = Some((i + 1, line.ends_with('\r')));
            }
        } else if inside && line.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
            let cr = if line.ends_with('\r') { "\r" } else { "" };
            *line = entry + cr;
            return lines.join("\n");
        }
    }
    match at {
        Some((i, cr)) => {
            lines.insert(i, entry + if cr { "\r" } else { "" });
            lines.join("\n")
        }
        None => append(ini, &format!("{wanted}\n{entry}")),
    }
}

/// Splits an INI into its sections: header and non-empty lines.
pub fn sections(ini: &str) -> Vec<(&str, Vec<&str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in ini.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match (header(line), out.last_mut()) {
            (Some(h), _) => out.push((h, vec![])),
            (None, Some((_, l))) => l.push(line),
            _ => {}
        }
    }
    out
}

/// Appends each section of `seed` that `ini` does not have.
pub fn add_missing_sections(ini: &str, seed: &str) -> String {
    let have: Vec<&str> = sections(ini).iter().map(|(h, _)| *h).collect();
    let mut out = ini.to_string();
    for (h, lines) in sections(seed).into_iter().filter(|(h, _)| !have.contains(h)) {
        out = append(&out, &format!("{h}\n{}", lines.join("\n")));
    }
    out
}

/// Text every SDL gamepad binding carries.
pub const SDL: &str = "SDL-";
/// Text every keyboard binding carries.
pub const KEYBOARD: &str = "Keyboard/";

/// Adds each section of gamepad bindings, unless that section already has
/// one. Emulators read repeated keys as alternatives, so keyboard bindings
/// keep working.
pub fn add_bindings(ini: &str, controls: &str) -> String {
    sections(controls).into_iter().fold(ini.to_string(), |out, (h, lines)| add_section_bindings(&out, h, &lines))
}

/// Inserts entries at the start of a section, creating it if needed, and
/// does nothing if it already mentions SDL devices. Entries that are not
/// bindings (a controller type, say) replace the current value instead of
/// sitting next to it.
pub fn add_section_bindings(ini: &str, head: &str, entries: &[&str]) -> String {
    let lines: Vec<&str> = ini.split('\n').collect();
    let Some(i) = lines.iter().position(|l| header(l) == Some(head)) else {
        return append(ini, &format!("{head}\n{}", entries.join("\n")));
    };
    if lines[i + 1..].iter().take_while(|l| header(l).is_none()).any(|l| l.contains(SDL)) {
        return ini.to_string();
    }
    let section = head.trim_matches(['[', ']']);
    let (bindings, settings): (Vec<&str>, Vec<&str>) = entries.iter().partition(|e| e.contains(SDL));
    let bindings: Vec<String> = bindings.into_iter().map(String::from).collect();
    settings.iter().filter_map(|s| s.split_once('=')).fold(insert(ini, section, &bindings), |acc, (k, v)| set(&acc, section, k.trim(), v.trim()))
}

/// Inserts entries at the start of a section, creating it if needed.
pub fn insert(ini: &str, section: &str, entries: &[String]) -> String {
    let head = format!("[{section}]");
    let mut lines: Vec<String> = ini.split('\n').map(String::from).collect();
    let Some(i) = lines.iter().position(|l| header(l) == Some(&head)) else {
        return append(ini, &format!("{head}\n{}", entries.join("\n")));
    };
    let cr = if lines[i].ends_with('\r') { "\r" } else { "" };
    lines.splice(i + 1..i + 1, entries.iter().map(|e| format!("{e}{cr}")));
    lines.join("\n")
}

/// Removes a section's bindings to a kind of device: [`SDL`] or
/// [`KEYBOARD`].
pub fn drop_bindings(ini: &str, section: &str, device: &str) -> String {
    let wanted = format!("[{section}]");
    let mut inside = false;
    ini.split('\n')
        .filter(|l| {
            if let Some(h) = header(l) {
                inside = h == wanted;
                return true;
            }
            !(inside && l.contains(device))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_values() {
        assert_eq!(set("[A]\nx = 1\n[B]\nx = 2\n", "B", "x", "3"), "[A]\nx = 1\n[B]\nx = 3\n");
        assert_eq!(set("[A]\nx = 1\n", "A", "y", "2"), "[A]\ny = 2\nx = 1\n");
        assert_eq!(set("[A]\nx = 1\n", "B", "y", "2"), "[A]\nx = 1\n\n[B]\ny = 2\n");
        assert_eq!(set("", "B", "y", "2"), "[B]\ny = 2\n");
        assert_eq!(set("[A]\r\nx = 1\r\n", "A", "x", "2"), "[A]\r\nx = 2\r\n");
        assert_eq!(set("[A]\r\nx = 1\r\n", "A", "y", "2"), "[A]\r\ny = 2\r\nx = 1\r\n");
    }

    #[test]
    fn bindings_go_next_to_the_keyboard_once() {
        let ini = "[Pad1]\nType = None\nUp = Keyboard/Up\n[X]\na = 1\n";
        let seed = "[Pad1]\nType = Analog\nUp = SDL-0/DPadUp\n\n[Pad2]\nUp = SDL-1/DPadUp\n";
        let out = add_bindings(ini, seed);
        assert_eq!(out, "[Pad1]\nUp = SDL-0/DPadUp\nType = Analog\nUp = Keyboard/Up\n[X]\na = 1\n\n[Pad2]\nUp = SDL-1/DPadUp\n");
        assert_eq!(add_bindings(&out, seed), out);
        assert_eq!(drop_bindings(&out, "Pad1", SDL).matches("SDL-").count(), 1);
        assert!(!drop_bindings(&out, "Pad1", KEYBOARD).contains("Keyboard"));
    }

    #[test]
    fn missing_sections() {
        let out = add_missing_sections("[A]\nx = 1\n", "[A]\nx = 9\n\n[B]\ny = 2\n");
        assert_eq!(out, "[A]\nx = 1\n\n[B]\ny = 2\n");
        assert_eq!(add_missing_sections(&out, "[A]\nx = 9\n[B]\n"), out);
    }
}
