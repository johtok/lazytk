use lazytk::model::{fuzzy, Filter, StoreSnapshot, Ticket};
use std::{fs, path::Path};
fn ticket(id: &str, status: &str, deps: &str) -> Ticket {
    Ticket::parse(Path::new("ticket.md"), format!("---\nid: {id}\nstatus: {status}\ndeps: [{deps}]\nextra: ignored\n---\n# Title {id}\n\n## Design\nSomething\n## Notes\n**2026-03-15**\nA note\n")).unwrap()
}
#[test]
fn parses_optional_fields_and_markdown() {
    let t = ticket("proj-1", "open", "");
    assert_eq!(t.title, "Title proj-1");
    assert_eq!(t.priority(), 2);
    assert!(t.meta.deps.is_empty());
    assert!(t.body.contains("## Notes\n**2026-03-15**"));
    assert!(t.meta.owner.is_none());
    let t = Ticket::parse(
        Path::new("x.md"),
        "---\r\nstatus: open\r\ntags: [ui, backend]\r\nexternal-ref: gh-123\r\n---\r\n# CRLF\r\n"
            .into(),
    )
    .unwrap();
    assert_eq!(t.meta.id, "x");
    assert_eq!(t.meta.external_ref.as_deref(), Some("gh-123"));
    assert_eq!(t.meta.tags, ["ui", "backend"]);
}
#[test]
fn malformed_files_warn_without_losing_valid_tickets() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("good.md"), ticket("good", "open", "").raw).unwrap();
    fs::write(
        dir.path().join("bad.md"),
        "---\nstatus: [broken\n---\n# Bad",
    )
    .unwrap();
    fs::write(dir.path().join("missing.md"), "# no yaml").unwrap();
    let store = StoreSnapshot::load(dir.path());
    assert_eq!(store.tickets.len(), 1);
    assert_eq!(store.warnings.len(), 2);
}
#[test]
fn readiness_missing_dependencies_and_cycles() {
    let mut store = StoreSnapshot::default();
    for t in [
        ticket("a", "closed", ""),
        ticket("b", "open", "a"),
        ticket("c", "open", "b"),
        ticket("d", "open", "missing"),
    ] {
        store.tickets.insert(t.meta.id.clone(), t);
    }
    assert!(store.ready(&store.tickets["b"]));
    assert!(store.blocked(&store.tickets["c"]));
    assert!(store.blocked(&store.tickets["d"]));
    assert!(!store.has_cycle());
    assert!(store
        .relations(&store.tickets["b"])
        .contains(&("dependent".into(), "c".into())));
    store
        .tickets
        .get_mut("b")
        .unwrap()
        .meta
        .deps
        .push("c".into());
    assert!(store.has_cycle());
    assert!(store
        .tree("b")
        .iter()
        .any(|(s, _)| s.contains("already shown")));
    assert!(store.tree("d").iter().any(|(s, _)| s.contains("missing")));
}
#[test]
fn fuzzy_and_actor_filters() {
    assert!(fuzzy("TP1", "Title proj-1"));
    assert!(!fuzzy("xyz", "Title proj-1"));
    let mut t = ticket("proj-1", "open", "");
    t.meta.owner = Some("agent-1".into());
    t.meta.tags = vec!["ui".into()];
    let f = Filter {
        owner: "@me".into(),
        tag: "ui".into(),
        ..Default::default()
    };
    assert!(f.matches(&t, "agent-1"));
    assert!(!f.matches(&t, "agent-2"));
    assert!(!StoreSnapshot::default().ready(&t));
}
