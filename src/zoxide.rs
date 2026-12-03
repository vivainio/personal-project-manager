//! Read-only access to the zoxide database, so the `zoxide` binary isn't needed.
//!
//! zoxide ships only a binary, so the relevant logic (database location, both
//! formats and frecency scoring) is adapted from its source, which is MIT
//! licensed, Copyright 2020 Ajeet D'Souza. See `LICENSE-zoxide`.
//!
//! * `db.txt` (zoxide 0.11+): one `<last_accessed> <rank> <path>` line per dir.
//! * `db.zo` (older): bincode with fixed-width little-endian integers,
//!   `u32 version, u64 count, count * (u64 len, path, f64 rank, u64 last_accessed)`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

const VERSION: u32 = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct Dir {
    pub path: PathBuf,
    pub rank: f64,
    pub last_accessed: u64,
}

impl Dir {
    /// zoxide's "frecency": rank weighted by how recently the dir was visited.
    pub fn score(&self, now: u64) -> f64 {
        let age = now.saturating_sub(self.last_accessed);
        if age < 3600 {
            self.rank * 4.0
        } else if age < 86_400 {
            self.rank * 2.0
        } else if age < 604_800 {
            self.rank * 0.5
        } else {
            self.rank * 0.25
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The database zoxide uses on this machine: `db.txt` if present, otherwise the
/// `db.zo` of older releases, which on macOS lived in a different directory.
pub fn default_db_path() -> Option<PathBuf> {
    let var = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    if let Some(dir) = var("_ZO_DATA_DIR") {
        return Some(pick_db(&dir, &dir));
    }
    let (current, legacy) = if cfg!(target_os = "windows") {
        let dir = var("LOCALAPPDATA")?;
        (dir.clone(), dir)
    } else {
        let xdg = var("XDG_DATA_HOME").or_else(|| Some(env::home_dir()?.join(".local/share")))?;
        let legacy = if cfg!(target_os = "macos") {
            env::home_dir()?.join("Library/Application Support")
        } else {
            xdg.clone()
        };
        (xdg, legacy)
    };
    Some(pick_db(&current.join("zoxide"), &legacy.join("zoxide")))
}

fn pick_db(current: &Path, legacy: &Path) -> PathBuf {
    let text = current.join("db.txt");
    let binary = legacy.join("db.zo");
    if !text.exists() && binary.exists() {
        binary
    } else {
        text
    }
}

/// Best frecency first.
pub fn sort(dirs: &mut [Dir], now: u64) {
    dirs.sort_by(|a, b| b.score(now).total_cmp(&a.score(now)));
}

/// Existing directories from the database, best frecency first.
pub fn load(path: &Path) -> Result<Vec<Dir>> {
    let bytes = fs::read(path)
        .with_context(|| format!("cannot read zoxide database {}", path.display()))?;
    let mut dirs = parse(&bytes).with_context(|| format!("cannot parse {}", path.display()))?;
    let now = now();
    dirs.retain(|d| d.path.is_dir());
    sort(&mut dirs, now);
    Ok(dirs)
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let Some((head, tail)) = input.split_at_checked(n) else {
        bail!("database is truncated");
    };
    *input = tail;
    Ok(head)
}

fn take_u64(input: &mut &[u8]) -> Result<u64> {
    Ok(u64::from_le_bytes(take(input, 8)?.try_into()?))
}

fn parse(bytes: &[u8]) -> Result<Vec<Dir>> {
    // The binary format starts with its version number, which text never does.
    if bytes.get(1..4) == Some(&[0, 0, 0]) {
        parse_binary(bytes)
    } else {
        parse_text(bytes)
    }
}

fn parse_text(bytes: &[u8]) -> Result<Vec<Dir>> {
    let text = std::str::from_utf8(bytes).context("invalid UTF-8")?;
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(i, line)| parse_line(line).with_context(|| format!("bad line {}", i + 1)))
        .collect()
}

fn parse_line(line: &str) -> Result<Dir> {
    const EXPECTED: &str = "expected: <timestamp> <rank> <path>";
    let (last_accessed, rest) = line
        .trim_start()
        .split_once(char::is_whitespace)
        .context(EXPECTED)?;
    let (rank, path) = rest
        .trim_start()
        .split_once(char::is_whitespace)
        .context(EXPECTED)?;
    let path = path.trim_start();
    let rank: f64 = rank.parse()?;
    if path.is_empty() || !rank.is_finite() {
        bail!(EXPECTED);
    }
    Ok(Dir {
        path: path.into(),
        rank,
        last_accessed: last_accessed.parse()?,
    })
}

fn parse_binary(mut input: &[u8]) -> Result<Vec<Dir>> {
    let version = u32::from_le_bytes(take(&mut input, 4)?.try_into()?);
    if version != VERSION {
        bail!("unsupported database version {version} (expected {VERSION})");
    }
    let count = take_u64(&mut input)?;
    let mut dirs = Vec::new();
    for _ in 0..count {
        let len = usize::try_from(take_u64(&mut input)?)?;
        let path = PathBuf::from(std::str::from_utf8(take(&mut input, len)?)?);
        let rank = f64::from_le_bytes(take(&mut input, 8)?.try_into()?);
        let last_accessed = take_u64(&mut input)?;
        dirs.push(Dir {
            path,
            rank,
            last_accessed,
        });
    }
    Ok(dirs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(dirs: &[(&str, f64, u64)]) -> Vec<u8> {
        let mut out = VERSION.to_le_bytes().to_vec();
        out.extend((dirs.len() as u64).to_le_bytes());
        for (path, rank, at) in dirs {
            out.extend((path.len() as u64).to_le_bytes());
            out.extend(path.as_bytes());
            out.extend(rank.to_le_bytes());
            out.extend(at.to_le_bytes());
        }
        out
    }

    #[test]
    fn parses_entries() {
        let dirs = parse(&encode(&[("/a", 1.5, 10), ("/b/ä", 2.0, 20)])).unwrap();
        assert_eq!(dirs.len(), 2);
        assert_eq!(dirs[1].path, PathBuf::from("/b/ä"));
        assert_eq!(dirs[0].rank, 1.5);
        assert_eq!(dirs[0].last_accessed, 10);
    }

    #[test]
    fn parses_text_format() {
        let raw = "\u{FEFF}0000000010\t0000001.50\t/a b\r\n\n0000000020\t0000002.00\t/c\n";
        let dirs = parse(raw.as_bytes()).unwrap();
        assert_eq!(dirs.len(), 2);
        assert_eq!(dirs[0].path, PathBuf::from("/a b"));
        assert_eq!((dirs[0].rank, dirs[0].last_accessed), (1.5, 10));
        assert!(parse(b"nonsense\n").is_err());
    }

    #[test]
    fn rejects_bad_input() {
        let mut bytes = encode(&[("/a", 1.0, 1)]);
        bytes.pop();
        assert!(parse(&bytes).is_err());
        bytes[0] = 9;
        assert!(parse(&bytes).is_err());
    }

    #[test]
    fn recent_visits_score_higher() {
        let dir = |at| Dir {
            path: "/a".into(),
            rank: 8.0,
            last_accessed: at,
        };
        let now = 10_000_000;
        assert_eq!(dir(now).score(now), 32.0);
        assert_eq!(dir(0).score(now), 2.0);
    }
}
