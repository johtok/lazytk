use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Frontmatter {
    pub id: String,
    pub status: String,
    pub deps: Vec<String>,
    pub links: Vec<String>,
    pub created: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub priority: Option<u8>,
    pub assignee: Option<String>,
    pub owner: Option<String>,
    pub external_ref: Option<String>,
    pub parent: Option<String>,
    pub tags: Vec<String>,
}
#[derive(Debug, Clone)]
pub struct Ticket {
    pub meta: Frontmatter,
    pub title: String,
    pub body: String,
    pub raw: String,
    pub path: PathBuf,
}
impl Ticket {
    pub fn parse(path: &Path, raw: String) -> Result<Self, String> {
        let raw_trim = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        let mut lines = raw_trim.lines();
        if lines.next().map(str::trim) != Some("---") {
            return Err("missing frontmatter".into());
        }
        let mut yaml = String::new();
        loop {
            match lines.next() {
                Some(line) if line.trim() == "---" => break,
                Some(line) => {
                    yaml.push_str(line);
                    yaml.push('\n');
                }
                None => return Err("unterminated frontmatter".into()),
            }
        }
        let mut meta: Frontmatter = serde_yaml::from_str(&yaml).map_err(|e| e.to_string())?;
        if meta.id.is_empty() {
            meta.id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .into();
        }
        if meta.id.is_empty()
            || meta.id.starts_with('-')
            || !matches!(meta.status.as_str(), "open" | "in_progress" | "closed")
        {
            return Err("invalid ID or status".into());
        }
        let body = lines.collect::<Vec<_>>().join("\n");
        let title = body
            .lines()
            .find_map(|l| l.strip_prefix("# "))
            .unwrap_or(&meta.id)
            .to_owned();
        Ok(Self {
            meta,
            title,
            body,
            raw,
            path: path.into(),
        })
    }
    pub fn priority(&self) -> u8 {
        self.meta.priority.unwrap_or(2)
    }
    pub fn owner(&self) -> &str {
        self.meta
            .owner
            .as_deref()
            .filter(|s| !s.is_empty())
            .or(self.meta.assignee.as_deref())
            .unwrap_or("")
    }
}
#[derive(Debug, Default)]
pub struct StoreSnapshot {
    pub tickets: BTreeMap<String, Ticket>,
    pub warnings: Vec<String>,
}
impl StoreSnapshot {
    pub fn load(dir: &Path) -> Self {
        let mut store = Self::default();
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) => {
                store.warnings.push(e.to_string());
                return store;
            }
        };
        for entry in entries {
            let path = match entry {
                Ok(e) => e.path(),
                Err(e) => {
                    store.warnings.push(e.to_string());
                    continue;
                }
            };
            if path.extension().and_then(|s| s.to_str()) != Some("md") {
                continue;
            }
            match fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|raw| Ticket::parse(&path, raw))
            {
                Ok(t) => {
                    if store.tickets.contains_key(&t.meta.id) {
                        store.warnings.push(format!("Duplicate ID: {}", t.meta.id));
                    } else {
                        store.tickets.insert(t.meta.id.clone(), t);
                    }
                }
                Err(e) => store.warnings.push(format!("{}: {e}", path.display())),
            }
        }
        store
    }
    pub fn unresolved(&self, t: &Ticket) -> Vec<String> {
        t.meta
            .deps
            .iter()
            .filter(|id| {
                self.tickets
                    .get(*id)
                    .map_or(true, |d| d.meta.status != "closed")
            })
            .cloned()
            .collect()
    }
    pub fn ready(&self, t: &Ticket) -> bool {
        t.meta.status == "open"
            && t.meta.owner.as_deref().unwrap_or("").is_empty()
            && self.unresolved(t).is_empty()
    }
    pub fn blocked(&self, t: &Ticket) -> bool {
        t.meta.status == "open" && !self.unresolved(t).is_empty()
    }
    pub fn relations(&self, t: &Ticket) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        for d in &t.meta.deps {
            rows.push(("prerequisite".into(), d.clone()));
        }
        for other in self.tickets.values() {
            if other.meta.deps.contains(&t.meta.id) {
                rows.push(("dependent".into(), other.meta.id.clone()));
            }
            if other.meta.parent.as_ref() == Some(&t.meta.id) {
                rows.push(("child".into(), other.meta.id.clone()));
            }
        }
        if let Some(p) = &t.meta.parent {
            rows.push(("parent".into(), p.clone()));
        }
        for l in &t.meta.links {
            rows.push(("link".into(), l.clone()));
        }
        rows
    }
    pub fn has_cycle(&self) -> bool {
        // Kahn's algorithm: only edges between known tickets participate.
        let mut degrees: BTreeMap<&str, usize> =
            self.tickets.keys().map(|k| (k.as_str(), 0)).collect();
        let mut reverse: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for t in self.tickets.values() {
            for d in &t.meta.deps {
                if degrees.contains_key(d.as_str()) {
                    *degrees.get_mut(t.meta.id.as_str()).unwrap() += 1;
                    reverse.entry(d).or_default().push(&t.meta.id);
                }
            }
        }
        let mut queue: Vec<_> = degrees
            .iter()
            .filter(|(_, n)| **n == 0)
            .map(|(k, _)| *k)
            .collect();
        let mut visited = 0;
        while let Some(id) = queue.pop() {
            visited += 1;
            if let Some(children) = reverse.get(id) {
                for child in children {
                    let n = degrees.get_mut(child).unwrap();
                    *n -= 1;
                    if *n == 0 {
                        queue.push(child);
                    }
                }
            }
        }
        visited != degrees.len()
    }
    pub fn tree(&self, root: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut stack = vec![(root.to_owned(), String::new())];
        while let Some((id, indent)) = stack.pop() {
            let Some(t) = self.tickets.get(&id) else {
                out.push((format!("{indent}{id} (missing)"), "missing".into()));
                continue;
            };
            let repeated = !seen.insert(id.clone());
            out.push((
                format!(
                    "{indent}{id} {}{}",
                    t.title,
                    if repeated { " (already shown)" } else { "" }
                ),
                t.meta.status.clone(),
            ));
            if !repeated {
                for d in t.meta.deps.iter().rev() {
                    stack.push((d.clone(), format!("{indent}  └─ ")));
                }
            }
        }
        out
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Ready,
    Active,
    Blocked,
    All,
    Closed,
}
impl Tab {
    pub const ALL: [Self; 5] = [
        Self::Ready,
        Self::Active,
        Self::Blocked,
        Self::All,
        Self::Closed,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Active => "Active",
            Self::Blocked => "Blocked",
            Self::All => "All",
            Self::Closed => "Closed",
        }
    }
    pub fn matches(self, store: &StoreSnapshot, t: &Ticket) -> bool {
        match self {
            Self::Ready => store.ready(t),
            Self::Active => t.meta.status == "in_progress",
            Self::Blocked => store.blocked(t),
            Self::All => true,
            Self::Closed => t.meta.status == "closed",
        }
    }
}
pub fn fuzzy(query: &str, candidate: &str) -> bool {
    let candidate = candidate.to_lowercase();
    let mut chars = candidate.chars();
    query.to_lowercase().chars().all(|q| chars.any(|c| c == q))
}
#[derive(Default, Debug, Clone)]
pub struct Filter {
    pub search: String,
    pub status: String,
    pub kind: String,
    pub priority: String,
    pub tag: String,
    pub owner: String,
}
impl Filter {
    pub fn matches(&self, t: &Ticket, actor: &str) -> bool {
        let eq = |q: &str, v: &str| q.is_empty() || q.eq_ignore_ascii_case(v);
        (self.search.is_empty()
            || fuzzy(
                &self.search,
                &format!(
                    "{} {} {} {} {}",
                    t.meta.id,
                    t.title,
                    t.owner(),
                    t.meta.tags.join(" "),
                    t.body
                ),
            ))
            && eq(&self.status, &t.meta.status)
            && eq(&self.kind, &t.meta.kind)
            && eq(&self.priority, &t.priority().to_string())
            && (self.tag.is_empty() || t.meta.tags.iter().any(|tag| eq(&self.tag, tag)))
            && eq(
                if self.owner == "@me" {
                    actor
                } else {
                    &self.owner
                },
                t.owner(),
            )
    }
}
#[derive(Default, Debug, Clone, Copy)]
pub enum Sort {
    #[default]
    Priority,
    Created,
    Id,
    Status,
}
impl Sort {
    pub fn next(self) -> Self {
        match self {
            Self::Priority => Self::Created,
            Self::Created => Self::Id,
            Self::Id => Self::Status,
            Self::Status => Self::Priority,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bom_and_missing_title_use_id() {
        let t = Ticket::parse(
            Path::new("x.md"),
            "\u{feff}---\nstatus: open\n---\nBody text".into(),
        )
        .unwrap();
        assert_eq!(t.title, "x");
        assert_eq!(t.body, "Body text");
    }

    #[test]
    fn missing_status_rejected() {
        assert!(Ticket::parse(Path::new("x.md"), "---\nid: x\n---\n# Title".into()).is_err());
    }
}
