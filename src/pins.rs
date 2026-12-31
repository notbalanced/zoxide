//! Named directory pins, stored in `pins.txt` next to the database.
//!
//! The file has one `<name><TAB><path>` line per pin. Names are matched
//! case-insensitively.

use std::path::PathBuf;
use std::{fs, io};

use anyhow::{Context, Result, bail};

use crate::{config, util};

pub struct Pins {
    path: PathBuf,
    entries: Vec<(String, String)>,
}

impl Pins {
    pub fn load() -> Result<Self> {
        Self::load_from(config::data_dir()?.join("pins.txt"))
    }

    pub fn load_from(path: PathBuf) -> Result<Self> {
        let entries = match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text)
                .with_context(|| format!("could not parse pins: {}", path.display()))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                return Err(e).with_context(|| format!("could not read pins: {}", path.display()));
            }
        };
        Ok(Self { path, entries })
    }

    fn parse(text: &str) -> Result<Vec<(String, String)>> {
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let mut entries = Vec::new();
        for (idx, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let (name, path) = line
                .split_once('\t')
                .with_context(|| format!("line {}: expected <name><TAB><path>", idx + 1))?;
            entries.push((name.to_string(), path.to_string()));
        }
        Ok(entries)
    }

    pub fn entries(&self) -> &[(String, String)] {
        &self.entries
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        let name = util::to_lowercase(name);
        self.entries
            .iter()
            .find(|(n, _)| util::to_lowercase(n) == name)
            .map(|(_, path)| path.as_str())
    }

    /// Adds a pin, replacing any existing pin with the same name.
    pub fn set(&mut self, name: &str, path: &str) -> Result<()> {
        if name.is_empty() || name.contains(['\t', '\r', '\n']) {
            bail!("invalid pin name: {name:?}");
        }
        if path.contains(['\t', '\r', '\n']) {
            bail!("invalid path: {path:?}");
        }

        let key = util::to_lowercase(name);
        match self.entries.iter_mut().find(|(n, _)| util::to_lowercase(n) == key) {
            Some(entry) => *entry = (name.to_string(), path.to_string()),
            None => self.entries.push((name.to_string(), path.to_string())),
        }
        Ok(())
    }

    /// Removes a pin. Returns whether it existed.
    pub fn remove(&mut self, name: &str) -> bool {
        let key = util::to_lowercase(name);
        let before = self.entries.len();
        self.entries.retain(|(n, _)| util::to_lowercase(n) != key);
        self.entries.len() != before
    }

    pub fn save(&self) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)
                .with_context(|| format!("unable to create data directory: {}", dir.display()))?;
        }

        let mut out = String::new();
        for (name, path) in &self.entries {
            out.push_str(name);
            out.push('\t');
            out.push_str(path);
            out.push('\n');
        }
        util::write(&self.path, out).context("could not write pins")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_replace() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pins.txt");

        let mut pins = Pins::load_from(path.clone()).unwrap();
        pins.set("Bp", "/tmp/bigproject").unwrap();
        pins.set("bp", "/tmp/other").unwrap(); // replaces, case-insensitive
        pins.set("docs", "/tmp/docs").unwrap();
        pins.save().unwrap();

        let pins = Pins::load_from(path).unwrap();
        assert_eq!(pins.entries().len(), 2);
        assert_eq!(pins.get("BP"), Some("/tmp/other"));
        assert_eq!(pins.get("missing"), None);
    }

    #[test]
    fn remove_and_invalid_names() {
        let dir = tempfile::tempdir().unwrap();
        let mut pins = Pins::load_from(dir.path().join("pins.txt")).unwrap();

        pins.set("a", "/tmp/a").unwrap();
        assert!(pins.set("", "/tmp/a").is_err());
        assert!(pins.set("a\tb", "/tmp/a").is_err());
        assert!(pins.remove("A"));
        assert!(!pins.remove("A"));
    }

    #[test]
    fn rejects_malformed_file() {
        assert!(Pins::parse("no-tab-here\n").is_err());
        assert_eq!(Pins::parse("\u{FEFF}a\t/x\n\n").unwrap().len(), 1);
    }
}
