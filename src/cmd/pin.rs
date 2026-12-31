use std::io::{self, Write};

use anyhow::{Result, bail};

use crate::cmd::{Pin, PinList, Run, Unpin};
use crate::error::BrokenPipeHandler;
use crate::pins::Pins;
use crate::{config, util};

impl Run for Pin {
    fn run(&self) -> Result<()> {
        let path = match &self.path {
            Some(path) => path.clone(),
            None => util::current_dir()?,
        };
        let path = if config::resolve_symlinks() {
            util::canonicalize(&path)?
        } else {
            util::resolve_path(&path)?
        };
        if !path.is_dir() {
            bail!("not a directory: {}", path.display());
        }
        let path = util::path_to_str(&path)?;

        let mut pins = Pins::load()?;
        pins.set(&self.name, path)?;
        pins.save()
    }
}

impl Run for Unpin {
    fn run(&self) -> Result<()> {
        let mut pins = Pins::load()?;
        if !pins.remove(&self.name) {
            bail!("no pin named: {}", self.name);
        }
        pins.save()
    }
}

impl Run for PinList {
    fn run(&self) -> Result<()> {
        let pins = Pins::load()?;
        let mut entries: Vec<_> = pins.entries().iter().collect();
        entries.sort_by_key(|(name, _)| util::to_lowercase(name));

        let width = entries.iter().map(|(name, _)| name.chars().count()).max().unwrap_or(0);
        let handle = &mut io::stdout().lock();
        for (name, path) in entries {
            if self.names {
                writeln!(handle, "{name}").pipe_exit("stdout")?;
                continue;
            }
            writeln!(handle, "{name:<width$}  {path}").pipe_exit("stdout")?;
        }
        Ok(())
    }
}
