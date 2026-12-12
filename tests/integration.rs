#![cfg(unix)]
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use lazytk::{
    app::{App, Effect},
    tk::{Action, Create, Runner},
    watch::StoreWatch,
};
use ratatui::{backend::TestBackend, Terminal};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    time::{Duration, Instant},
};
fn fixture(wrapper: bool) -> (tempfile::TempDir, Runner) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(".tickets");
    fs::create_dir(&dir).unwrap();
    let bin = tmp.path().join("tk");
    let help = if wrapper {
        "create claim TASK_ACTOR close release reopen dep undep add-note"
    } else {
        "create start close status dep undep link unlink add-note"
    };
    fs::write(
        &bin,
        format!(
            r#"#!/usr/bin/env bash
set -eu
if [[ "$1" == --help ]]; then echo '{help}'; exit 0; fi
printf 'actor=%s\ndir=%s\n' "${{TASK_ACTOR:-}}" "$TICKETS_DIR" >> "$TICKETS_DIR/calls"
printf '<%s>\n' "$@" >> "$TICKETS_DIR/calls"
if [[ "$1" == claim && "$2" == denied ]]; then echo 'owned by another agent' >&2; exit 7; fi
"#
        ),
    )
    .unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    let runner = Runner::new(bin, dir, "agent-1".into()).unwrap();
    (tmp, runner)
}
fn calls(dir: &Path) -> String {
    fs::read_to_string(dir.join("calls")).unwrap_or_default()
}
#[test]
fn wrapper_arguments_environment_and_errors() {
    let (_tmp, mut r) = fixture(true);
    assert!(r.caps.ownership);
    assert!(r.caps.claim);
    r.execute(Action::Claim("abc".into())).unwrap();
    r.execute(Action::Close("abc".into(), "cargo test passed".into()))
        .unwrap();
    r.execute(Action::Release("xyz".into(), "handoff".into()))
        .unwrap();
    r.execute(Action::Dep("abc".into(), "xyz".into())).unwrap();
    r.execute(Action::Undep("abc".into(), "xyz".into()))
        .unwrap();
    r.execute(Action::Reopen("abc".into())).unwrap();
    r.execute(Action::Note(
        "abc".into(),
        "multiline\ntext; $(literal)".into(),
    ))
    .unwrap();
    r.execute(Action::Create(Create {
        title: "New ticket".into(),
        kind: "task".into(),
        priority: "1".into(),
        tags: "ui,test".into(),
        parent: "abc".into(),
        description: "Some text".into(),
        ..Default::default()
    }))
    .unwrap();
    let log = calls(&r.dir);
    assert!(log.contains(&format!(
        "actor=agent-1\ndir={}\n<claim>\n<abc>",
        r.dir.display()
    )));
    assert!(log.contains("<close>\n<abc>\n<cargo test passed>"));
    assert!(log.contains("<release>\n<xyz>\n<handoff>"));
    assert!(log.contains("<dep>\n<abc>\n<xyz>"));
    assert!(log.contains("<undep>\n<abc>\n<xyz>"));
    assert!(log.contains("<reopen>\n<abc>"));
    assert!(log.contains("<add-note>\n<abc>\n<multiline\ntext; $(literal)>"));
    assert!(log.contains("<create>\n<New ticket>\n<-d>\n<Some text>\n<-t>\n<task>\n<-p>\n<1>\n<--parent>\n<abc>\n<--tags>\n<ui,test>"));
    assert!(r.execute(Action::Close("abc".into(), "".into())).is_err());
    assert!(r
        .execute(Action::Claim("denied".into()))
        .unwrap_err()
        .contains("owned by another agent"));
    assert_eq!(r.log.last().unwrap().exit, Some(7));
    r.actor.clear();
    let before = calls(&r.dir);
    assert!(r.execute(Action::Claim("abc".into())).is_err());
    assert_eq!(calls(&r.dir), before);
}
#[test]
fn upstream_uses_start_status_and_links() {
    let (_tmp, mut r) = fixture(false);
    assert!(!r.caps.ownership);
    r.execute(Action::Claim("abc".into())).unwrap();
    r.execute(Action::Close("abc".into(), "evidence".into()))
        .unwrap();
    r.execute(Action::Release("abc".into(), "".into())).unwrap();
    r.execute(Action::Reopen("abc".into())).unwrap();
    r.execute(Action::Link("abc".into(), "xyz".into())).unwrap();
    r.execute(Action::Unlink("abc".into(), "xyz".into()))
        .unwrap();
    let log = calls(&r.dir);
    assert!(log.contains("<start>\n<abc>"));
    assert!(log.contains("<add-note>\n<abc>\n<evidence>"));
    assert!(log.contains("<close>\n<abc>\nactor="));
    assert!(log.contains("<status>\n<abc>\n<open>"));
    assert!(log.contains("<link>\n<abc>\n<xyz>"));
    assert!(log.contains("<unlink>\n<abc>\n<xyz>"));
}
fn key(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}
fn seed(dir: &Path) {
    fs::write(dir.join("abc.md"),"---\nid: abc\nstatus: open\npriority: 1\ntype: feature\ndeps: []\n---\n# First ticket\n\n## Acceptance Criteria\nWorks\n").unwrap();
}
#[test]
fn key_dispatch_and_read_only_render() {
    let (_tmp, r) = fixture(true);
    seed(&r.dir);
    let original = fs::read(r.dir.join("abc.md")).unwrap();
    let mut app = App::new(r);
    assert_eq!(app.selected_id().as_deref(), Some("abc"));
    app.key(key('c'));
    assert!(calls(&app.runner.dir).contains("<claim>\n<abc>"));
    app.key(key('x'));
    for c in "proof".chars() {
        app.key(key(c));
    }
    app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(calls(&app.runner.dir).contains("<close>\n<abc>\n<proof>"));
    app.key(key('/'));
    for c in "First".chars() {
        app.key(key(c));
    }
    assert_eq!(app.visible().len(), 1);
    app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    for (w, h) in [(12, 4), (40, 12), (80, 24), (120, 40), (200, 55)] {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| lazytk::ui::render(f, &mut app)).unwrap();
        if w >= 80 {
            let rendered = format!("{:?}", terminal.backend().buffer());
            assert!(rendered.contains("lazytk"));
        }
        app.key(key('?'));
        terminal.draw(|f| lazytk::ui::render(f, &mut app)).unwrap();
        app.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    }
    assert_eq!(fs::read(app.runner.dir.join("abc.md")).unwrap(), original);
    assert_eq!(app.key(key('q')), Effect::Quit);
}
#[test]
fn external_changes_are_debounced() {
    let (_tmp, r) = fixture(false);
    let mut watch = StoreWatch::new(&r.dir).unwrap();
    seed(&r.dir);
    let start = Instant::now();
    while !watch.changed() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(30));
    }
}
#[test]
fn create_actor_filter_and_dependency_modals_dispatch() {
    let (_tmp, r) = fixture(true);
    seed(&r.dir);
    fs::write(
        r.dir.join("xyz.md"),
        "---\nid: xyz\nstatus: closed\n---\n# Prerequisite\n",
    )
    .unwrap();
    let mut app = App::new(r);
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    let submit = KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL);
    app.key(key('A'));
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    app.paste("agent-2");
    app.key(enter);
    assert_eq!(app.runner.actor, "agent-2");
    app.key(key('n'));
    app.paste("From modal");
    app.key(submit);
    assert!(calls(&app.runner.dir).contains("<create>\n<From modal>"));
    app.key(key('d'));
    app.paste("Prereq");
    app.key(enter);
    assert!(calls(&app.runner.dir).contains("<dep>\n<abc>\n<xyz>"));
    app.key(key('a'));
    app.paste("First line\nSecond line");
    app.key(enter);
    assert!(calls(&app.runner.dir).contains("<add-note>\n<abc>\n<First line\nSecond line>"));
    app.key(key('f'));
    app.paste("closed");
    app.key(submit);
    assert_eq!(app.selected_id().as_deref(), Some("xyz"));
    app.key(key('e'));
    assert_eq!(app.key(enter), Effect::Edit("xyz".into()));
}
