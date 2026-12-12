use clap::Parser;
use std::{io, path::PathBuf};

#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Cli {
    #[arg(long, env = "TICKETS_DIR")]
    pub dir: Option<PathBuf>,
    #[arg(long, env = "TASK_ACTOR")]
    pub actor: Option<String>,
    #[arg(long, default_value = "tk")]
    pub tk_bin: PathBuf,
}
impl Cli {
    pub fn store(&self) -> io::Result<PathBuf> {
        if let Some(dir) = &self.dir {
            let dir = dir.canonicalize()?;
            if !dir.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "--dir must be a ticket directory",
                ));
            }
            return Ok(dir);
        }
        let cwd = std::env::current_dir()?;
        cwd.ancestors()
            .map(|p| p.join(".tickets"))
            .find(|p| p.is_dir())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "No .tickets directory; use --dir")
            })?
            .canonicalize()
    }
}
