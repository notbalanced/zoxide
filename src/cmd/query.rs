use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::cmd::{Query, Run};
use crate::config;
use crate::db::{self, Database, Dir, Epoch, StreamOptions};
use crate::error::{BrokenPipeHandler, SilentExit};
use crate::pins::Pins;
use crate::util::{self, Fzf, FzfChild};

impl Run for Query {
    fn run(&self) -> Result<()> {
        if self.query_pin()? {
            return Ok(());
        }
        if self.pin {
            bail!(SilentExit { code: 1 });
        }
        db::with(|db| self.query(db))
    }
}

impl Query {
    /// If the first keyword exactly matches a pin name and the rest (if any)
    /// name a subdirectory of the pinned directory, prints that directory and
    /// returns `true`. Pins are checked before the database, so a pin always
    /// wins over fuzzy matches.
    fn query_pin(&self) -> Result<bool> {
        if self.interactive || self.list || self.all || self.score {
            return Ok(false);
        }
        let Some((name, subdirs)) = self.keywords.split_first() else {
            return Ok(false);
        };

        let Some(pins) = Self::load_pins() else {
            return Ok(false);
        };
        let Some(path) = pins.get(name) else {
            return Ok(false);
        };

        let mut path = PathBuf::from(path);
        for component in subdirs.iter().flat_map(|subdir| Path::new(subdir).components()) {
            // Don't let `..` or absolute paths escape the pinned directory.
            let Component::Normal(component) = component else {
                return Ok(false);
            };
            path.push(component);
        }
        if !path.is_dir() {
            return Ok(false);
        }

        // The pin is already normalized, but the subdirectories are as typed.
        #[cfg(windows)]
        let path = if subdirs.is_empty() { path } else { util::normalize_case(path) };
        writeln!(io::stdout(), "{}", util::path_to_str(&path)?).pipe_exit("stdout")?;
        Ok(true)
    }

    /// Loads the pins. A broken pins file shouldn't stop normal navigation, so
    /// errors are only printed.
    fn load_pins() -> Option<Pins> {
        Pins::load().map_err(|e| _ = writeln!(io::stderr(), "zoxide: {e:#}")).ok()
    }

    /// Pins to show in interactive mode, sorted by name. The keywords can match
    /// either the pin's name or its path.
    fn interactive_pins(&self) -> Vec<(String, String)> {
        let Some(pins) = Self::load_pins() else {
            return Vec::new();
        };
        let keywords: Vec<_> = self.keywords.iter().map(util::to_lowercase).collect();

        let mut entries: Vec<_> = pins
            .entries()
            .iter()
            .filter(|(name, path)| {
                let name = util::to_lowercase(name);
                (keywords.iter().all(|keyword| name.contains(keyword.as_str()))
                    || db::matches_keywords(path, &keywords))
                    && !self.is_excluded(path)
                    && self.base_dir.as_ref().is_none_or(|base| Path::new(path).starts_with(base))
                    && (self.all || Path::new(path).is_dir())
            })
            .cloned()
            .collect();
        entries.sort_by_key(|(name, _)| util::to_lowercase(name));
        entries
    }

    fn is_excluded(&self, path: &str) -> bool {
        self.exclude.as_deref().is_some_and(|exclude| util::paths_equal(path, exclude))
    }

    fn query(&self, db: &mut Database<'_>) -> Result<()> {
        let now = util::current_time()?;

        let mut options = StreamOptions::new(now)
            .with_keywords(self.keywords.iter().map(|s| s.as_str()))
            .with_base_dir(self.base_dir.clone());
        if !self.all {
            options = options.with_exists(true).with_resolve_symlinks(config::resolve_symlinks());
        }
        let stream = db::stream(db, options);

        if self.interactive {
            self.query_interactive(stream, now)
        } else if self.list {
            self.query_list(stream, now)
        } else {
            self.query_first(stream, now)
        }
    }

    fn query_interactive<'a>(
        &self,
        stream: impl Iterator<Item = Dir<'a>>,
        now: Epoch,
    ) -> Result<()> {
        let pins = self.interactive_pins();
        let mut fzf = Self::get_fzf(!pins.is_empty())?;

        let selection = 'select: {
            // Pins come first, and replace the database entry for the same path.
            for (name, path) in &pins {
                if let Some(selection) = fzf.write_pin(name, path)? {
                    break 'select selection;
                }
            }
            for dir in stream {
                if self.is_excluded(&dir.path)
                    || pins.iter().any(|(_, path)| util::paths_equal(path, &dir.path))
                {
                    continue;
                }
                if let Some(selection) = fzf.write(&dir, now)? {
                    break 'select selection;
                }
            }
            fzf.wait()?
        };

        let stdout = &mut io::stdout();
        if self.score {
            write!(stdout, "{selection}").pipe_exit("stdout")?;
        } else {
            let (_, path) =
                selection.split_once('\t').context("could not read selection from fzf")?;
            write!(stdout, "{path}").pipe_exit("stdout")?;
        }
        stdout.flush().pipe_exit("stdout")
    }

    fn query_list<'a>(&self, stream: impl Iterator<Item = Dir<'a>>, now: Epoch) -> Result<()> {
        let handle = &mut io::stdout().lock();
        for dir in stream.filter(|dir| !self.is_excluded(&dir.path)) {
            let dir = if self.score { dir.display().with_score(now) } else { dir.display() };
            writeln!(handle, "{dir}").pipe_exit("stdout")?;
        }
        Ok(())
    }

    fn query_first<'a>(&self, stream: impl Iterator<Item = Dir<'a>>, now: Epoch) -> Result<()> {
        let handle = &mut io::stdout();

        let mut stream = stream.peekable();
        stream.peek().context("no match found")?;
        let dir = stream
            .find(|dir| !self.is_excluded(&dir.path))
            .context("you are already in the only match")?;

        // Windows paths are case-insensitive: always print the on-disk spelling.
        // Imported entries, and ones written by older versions, may not have it.
        #[cfg(windows)]
        let dir = Dir {
            path: std::borrow::Cow::Owned(util::normalize_case_str(dir.path.as_ref())),
            ..dir
        };

        let dir = if self.score { dir.display().with_score(now) } else { dir.display() };
        writeln!(handle, "{dir}").pipe_exit("stdout")
    }

    fn get_fzf(has_pins: bool) -> Result<FzfChild> {
        let mut fzf = Fzf::new()?;
        if has_pins {
            // Pin names are in the first field, so make it searchable too.
            fzf.args(["--nth=1,2"]);
        }
        if let Some(fzf_opts) = config::fzf_opts() {
            fzf.env("FZF_DEFAULT_OPTS", fzf_opts)
        } else {
            fzf.args([
                // Search mode
                "--exact",
                // Search result
                "--no-sort",
                // Interface
                "--bind=ctrl-z:ignore,btab:up,tab:down",
                "--cycle",
                "--keep-right",
                // Layout
                "--border=sharp", // rounded edges don't display correctly on some terminals
                "--height=45%",
                "--info=inline",
                "--layout=reverse",
                // Display
                "--tabstop=1",
                // Scripting
                "--exit-0",
            ])
            .enable_preview()
        }
        .spawn()
    }
}
