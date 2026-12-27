//! PlayStation PARAM.SFO files.

use anyhow::{Result, bail};
use std::{collections::HashMap, path::Path};

/// Reads the values of a PARAM.SFO keyed by name (TITLE, TITLE_ID, …).
/// Damaged entries are skipped.
pub fn read(path: &Path) -> Result<HashMap<String, String>> {
    parse(&std::fs::read(path)?)
}

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize)
}

pub(crate) fn parse(b: &[u8]) -> Result<HashMap<String, String>> {
    if b.len() < 20 || !b.starts_with(b"\0PSF") {
        bail!("PARAM.SFO inválido");
    }
    let (keys, data, count) = (u32_at(b, 8).unwrap(), u32_at(b, 12).unwrap(), u32_at(b, 16).unwrap());
    let mut out = HashMap::new();
    for i in 0..count {
        if 20 + i * 16 + 16 > b.len() {
            break;
        }
        if let Some((k, v)) = entry(b, 20 + i * 16, keys, data) {
            out.insert(k, v);
        }
    }
    Ok(out)
}

fn entry(b: &[u8], e: usize, keys: usize, data: usize) -> Option<(String, String)> {
    let key = b.get(keys.checked_add(u16_at(b, e)?)?..)?;
    let key = &key[..key.iter().position(|&c| c == 0)?];
    let start = data.checked_add(u32_at(b, e + 12)?)?;
    let value = b.get(start..start.checked_add(u32_at(b, e + 4)?)?)?;
    let value = if u16_at(b, e + 2)? == 0x0404 {
        u32_at(value, 0)?.to_string()
    } else {
        String::from_utf8_lossy(value).trim_end_matches('\0').to_string()
    };
    Some((String::from_utf8_lossy(key).into_owned(), value))
}

/// Builds a PARAM.SFO, for tests.
#[cfg(test)]
pub fn build(kv: &[(&str, &str)]) -> Vec<u8> {
    let (mut keys, mut data, mut entries) = (vec![], vec![], vec![]);
    for (k, v) in kv {
        let len = (v.len() + 1) as u32;
        entries.extend((keys.len() as u16).to_le_bytes());
        entries.extend(0x0204u16.to_le_bytes());
        entries.extend(len.to_le_bytes());
        entries.extend(len.to_le_bytes());
        entries.extend((data.len() as u32).to_le_bytes());
        keys.extend(k.as_bytes());
        keys.push(0);
        data.extend(v.as_bytes());
        data.push(0);
    }
    let start = 20 + entries.len() as u32;
    let mut out = b"\0PSF".to_vec();
    out.extend(0x101u32.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend((start + keys.len() as u32).to_le_bytes());
    out.extend((kv.len() as u32).to_le_bytes());
    out.extend(entries);
    out.extend(keys);
    out.extend(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_survives_damage() {
        let b = build(&[("TITLE", "Demon's Souls"), ("TITLE_ID", "BLUS30443")]);
        let m = parse(&b).unwrap();
        assert_eq!(m["TITLE"], "Demon's Souls");
        assert_eq!(m["TITLE_ID"], "BLUS30443");
        for n in 0..b.len() {
            let _ = parse(&b[..n]); // must not panic
        }
        let mut bad = b.clone();
        bad[20..36].fill(0xff);
        assert_eq!(parse(&bad).unwrap().len(), 1);
    }
}
