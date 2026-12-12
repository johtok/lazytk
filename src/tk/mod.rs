//! The only mutation boundary. Never open ticket files for writing.
use std::{
    io,
    path::PathBuf,
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Copy, Default)]
pub struct Capabilities {
    pub ownership: bool,
    pub claim: bool,
    pub edit: bool,
    pub links: bool,
}
impl Capabilities {
    pub fn from_help(help: &str) -> Self {
        let has = |word: &str| {
            help.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|w| w == word)
        };
        Self {
            ownership: has("claim") || has("TASK_ACTOR"),
            claim: has("claim"),
            edit: has("edit"),
            links: has("link") && has("unlink"),
        }
    }
}
#[derive(Debug, Default, Clone)]
pub struct Create {
    pub title: String,
    pub kind: String,
    pub priority: String,
    pub tags: String,
    pub parent: String,
    pub description: String,
    pub design: String,
    pub acceptance: String,
    pub assignee: String,
    pub external_ref: String,
}
#[derive(Debug, Clone)]
pub enum Action {
    Create(Create),
    Claim(String),
    Close(String, String),
    Release(String, String),
    Reopen(String),
    Note(String, String),
    Dep(String, String),
    Undep(String, String),
    Link(String, String),
    Unlink(String, String),
}
#[derive(Debug, Clone)]
pub struct LogEntry {
    pub command: String,
    pub exit: Option<i32>,
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}
#[derive(Debug)]
pub struct Runner {
    pub bin: PathBuf,
    pub dir: PathBuf,
    pub actor: String,
    pub caps: Capabilities,
    pub log: Vec<LogEntry>,
}
impl Runner {
    pub fn new(bin: PathBuf, dir: PathBuf, actor: String) -> io::Result<Self> {
        let bin = if bin.components().count() > 1 {
            bin.canonicalize()?
        } else {
            bin
        };
        let mut runner = Self {
            bin,
            dir,
            actor,
            caps: Capabilities::default(),
            log: Vec::new(),
        };
        let help = runner.run(&["--help".into()])?;
        if !help.success && help.stdout.trim().is_empty() {
            return Err(io::Error::other(format!(
                "tk --help failed: {}",
                help.stderr.trim()
            )));
        }
        runner.caps = Capabilities::from_help(&format!("{}\n{}", help.stdout, help.stderr));
        Ok(runner)
    }
    pub fn command(&self, args: &[String]) -> Command {
        let mut cmd = Command::new(&self.bin);
        cmd.args(args)
            .env("TICKETS_DIR", &self.dir)
            .env_remove("TASK_ACTOR");
        if !self.actor.trim().is_empty() {
            cmd.env("TASK_ACTOR", &self.actor);
        }
        if let Some(parent) = self.dir.parent() {
            cmd.current_dir(parent);
        }
        cmd
    }
    pub fn run(&mut self, args: &[String]) -> io::Result<LogEntry> {
        let command = format!(
            "{:?} {}",
            self.bin,
            args.iter()
                .map(|a| format!("{a:?}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let entry = match self.command(args).stdin(Stdio::null()).output() {
            Ok(out) => LogEntry {
                command,
                exit: out.status.code(),
                success: out.status.success(),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            },
            Err(e) => {
                self.log.push(LogEntry {
                    command,
                    exit: None,
                    success: false,
                    stdout: String::new(),
                    stderr: e.to_string(),
                });
                return Err(e);
            }
        };
        self.log.push(entry.clone());
        if self.log.len() > 500 {
            self.log.remove(0);
        }
        Ok(entry)
    }
    pub fn execute(&mut self, action: Action) -> Result<(), String> {
        let id_ok = |id: &str| {
            !id.is_empty() && !id.starts_with('-') && !id.chars().any(char::is_whitespace)
        };
        let args = match action {
            Action::Create(c) => {
                if c.title.trim().is_empty() || c.title.starts_with('-') {
                    return Err("A non-option title is required".into());
                }
                if !matches!(
                    c.kind.as_str(),
                    "bug" | "feature" | "task" | "epic" | "chore"
                ) || !matches!(c.priority.as_str(), "0" | "1" | "2" | "3" | "4")
                {
                    return Err("Invalid type or priority (0–4)".into());
                }
                let mut args = vec!["create".into(), c.title];
                for (flag, val) in [
                    ("-d", c.description),
                    ("--design", c.design),
                    ("--acceptance", c.acceptance),
                    ("-t", c.kind),
                    ("-p", c.priority),
                    ("-a", c.assignee),
                    ("--external-ref", c.external_ref),
                    ("--parent", c.parent),
                    ("--tags", c.tags),
                ] {
                    if !val.is_empty() {
                        args.extend([flag.into(), val]);
                    }
                }
                args
            }
            other => {
                if self.caps.ownership && self.actor.trim().is_empty() {
                    return Err("Set TASK_ACTOR with A before mutating a ticket".into());
                }
                let (id, command, extra) = match other {
                    Action::Claim(id) => {
                        (id, if self.caps.claim { "claim" } else { "start" }, vec![])
                    }
                    Action::Close(id, evidence) => {
                        if self.caps.ownership && evidence.trim().is_empty() {
                            return Err("Verification evidence required".into());
                        }
                        if !self.caps.ownership && !evidence.trim().is_empty() {
                            self.execute(Action::Note(id.clone(), evidence.clone()))?;
                        }
                        (
                            id,
                            "close",
                            if self.caps.ownership {
                                vec![evidence]
                            } else {
                                vec![]
                            },
                        )
                    }
                    Action::Release(id, reason) => {
                        if self.caps.ownership {
                            if reason.trim().is_empty() {
                                return Err("Release reason required".into());
                            }
                            (id, "release", vec![reason])
                        } else {
                            if !reason.trim().is_empty() {
                                self.execute(Action::Note(id.clone(), reason))?;
                            }
                            (id, "status", vec!["open".into()])
                        }
                    }
                    Action::Reopen(id) => {
                        if self.caps.ownership {
                            (id, "reopen", vec![])
                        } else {
                            (id, "status", vec!["open".into()])
                        }
                    }
                    Action::Note(id, note) => {
                        if note.trim().is_empty() {
                            return Err("Note required".into());
                        }
                        (id, "add-note", vec![note])
                    }
                    Action::Dep(id, d) => {
                        if !id_ok(&d) || d == id {
                            return Err("Invalid dependency".into());
                        }
                        (id, "dep", vec![d])
                    }
                    Action::Undep(id, d) => {
                        if !id_ok(&d) {
                            return Err("Invalid dependency".into());
                        }
                        (id, "undep", vec![d])
                    }
                    Action::Link(id, d) => {
                        if !self.caps.links || !id_ok(&d) || d == id {
                            return Err("Link unsupported or invalid".into());
                        }
                        (id, "link", vec![d])
                    }
                    Action::Unlink(id, d) => {
                        if !self.caps.links || !id_ok(&d) {
                            return Err("Unlink unsupported or invalid".into());
                        }
                        (id, "unlink", vec![d])
                    }
                    Action::Create(_) => unreachable!(),
                };
                if !id_ok(&id) {
                    return Err("Invalid ticket ID".into());
                }
                let mut args = vec![command.into(), id];
                args.extend(extra);
                args
            }
        };
        let result = self.run(&args).map_err(|e| e.to_string())?;
        if result.success {
            Ok(())
        } else {
            Err(format!(
                "tk failed: {}{}",
                result.stderr.trim(),
                result.stdout.trim()
            ))
        }
    }
    /// A supported tk edit command owns its own locking contract. Never launch an editor on a ticket directly.
    pub fn edit(&mut self, id: &str) -> Result<(), String> {
        if !self.caps.edit {
            return Err("This tk has no edit command".into());
        }
        if self.caps.ownership && self.actor.trim().is_empty() {
            return Err("Set TASK_ACTOR first".into());
        }
        if id.starts_with('-') || id.is_empty() {
            return Err("Invalid ID".into());
        }
        let args = ["edit".into(), id.into()];
        let exit = self.command(&args).status().map_err(|e| e.to_string())?;
        self.log.push(LogEntry {
            command: format!("{:?} edit {id:?}", self.bin),
            exit: exit.code(),
            success: exit.success(),
            stdout: String::new(),
            stderr: String::new(),
        });
        if exit.success() {
            Ok(())
        } else {
            Err(format!("tk edit: {exit}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capability_detection_checks_complete_tokens() {
        let c = Capabilities::from_help("start close status link unlink");
        assert!(!c.ownership && !c.claim && c.links);
        let c = Capabilities::from_help("TASK_ACTOR start release close");
        assert!(c.ownership && !c.claim && !c.links);
        assert!(!Capabilities::from_help("disclaimer reclaim linkable").ownership);
        assert!(Capabilities::from_help("claim edit").edit);
    }
}
