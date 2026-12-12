use crate::{
    app::{App, Modal, Pane},
    model::Tab,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

const ACCENT: Color = Color::Cyan;
fn block(title: &str, focused: bool) -> Block<'_> {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if focused { ACCENT } else { Color::DarkGray }))
}
fn status(s: &str) -> Color {
    match s {
        "closed" => Color::Green,
        "in_progress" => Color::Yellow,
        "open" => Color::Cyan,
        _ => Color::Red,
    }
}
fn selected(line: Line<'_>, yes: bool) -> Line<'_> {
    if yes {
        line.style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        line
    }
}
fn split(
    area: Rect,
    direction: Direction,
    constraints: impl IntoIterator<Item = Constraint>,
) -> std::rc::Rc<[Rect]> {
    Layout::default()
        .direction(direction)
        .constraints(constraints)
        .split(area)
}
fn tabs(area: Rect, names: &[&str], active: usize, hits: &mut Vec<(Rect, usize)>) -> Line<'static> {
    let mut x = area.x;
    let mut spans = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let width = name.len() as u16 + 2;
        if x < area.right() {
            hits.push((Rect::new(x, area.y, width.min(area.right() - x), 1), i));
        }
        x = x.saturating_add(width);
        spans.push(Span::styled(
            format!(" {name} "),
            if i == active {
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            },
        ));
    }
    Line::from(spans)
}
fn body_lines(body: &str) -> Vec<Line<'static>> {
    let mut code = false;
    body.lines()
        .map(|line| {
            if line.starts_with("```") {
                code = !code;
            }
            let style = if code || line.starts_with("```") {
                Style::default().fg(Color::Green)
            } else if line.starts_with('#') {
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
            } else if line.starts_with("**") {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            Line::styled(line.to_owned(), style)
        })
        .collect()
}
fn body_scroll(f: &mut Frame, area: Rect, lines: Vec<Line<'static>>, scroll: &mut u16) {
    // Estimate wrapped rows to avoid scrolling beyond the text; actual wrapping is ratatui's.
    let width = usize::from(area.width.max(1));
    let height: usize = lines.iter().map(|l| l.width().max(1).div_ceil(width)).sum();
    *scroll = (*scroll).min(
        height
            .saturating_sub(area.height as usize)
            .min(u16::MAX as usize) as u16,
    );
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((*scroll, 0)),
        area,
    );
}
pub fn render(f: &mut Frame, app: &mut App) {
    let a = f.area();
    app.hitboxes = [Rect::default(); 5];
    app.tab_hits.clear();
    if a.width < 18 || a.height < 6 {
        f.render_widget(Paragraph::new("Resize terminal (q quits)"), a);
        return;
    }
    let vertical = split(
        a,
        Direction::Vertical,
        [
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(2),
        ],
    );
    let cycle = app.store.has_cycle();
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                " lazytk ",
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(if app.runner.caps.ownership {
                " ownership / locking "
            } else {
                " upstream tk "
            }),
            Span::styled(
                if cycle { "  CYCLE " } else { "" },
                Style::default().fg(Color::Red),
            ),
            Span::styled(
                if !app.store.warnings.is_empty() {
                    format!("  ! {} parse warning(s)", app.store.warnings.len())
                } else {
                    String::new()
                },
                Style::default().fg(Color::Yellow),
            ),
        ])),
        vertical[0],
    );
    let content = vertical[1];
    let columns = split(
        content,
        Direction::Horizontal,
        [
            Constraint::Percentage(match app.zoom.cmp(&0) {
                std::cmp::Ordering::Greater => 100,
                std::cmp::Ordering::Less => 0,
                std::cmp::Ordering::Equal => 38,
            }),
            Constraint::Min(0),
        ],
    );
    if columns[0].width > 0 {
        let left = split(
            columns[0],
            Direction::Vertical,
            [
                Constraint::Length(if content.height >= 20 { 7 } else { 4 }),
                Constraint::Min(3),
                Constraint::Percentage(if content.height >= 15 { 24 } else { 20 }),
                Constraint::Percentage(if app.log_visible { 24 } else { 0 }),
            ],
        );
        app.hitboxes[0] = left[0];
        app.hitboxes[1] = left[1];
        app.hitboxes[2] = left[2];
        app.hitboxes[3] = left[3];
        let b = block("1 Store", app.pane == Pane::Store);
        let inner = b.inner(left[0]);
        f.render_widget(b, left[0]);
        let counts: Vec<_> = [Tab::Ready, Tab::Active, Tab::Blocked, Tab::Closed]
            .iter()
            .map(|tab| {
                format!(
                    "{} {}",
                    tab.label(),
                    app.store
                        .tickets
                        .values()
                        .filter(|t| tab.matches(&app.store, t))
                        .count()
                )
            })
            .collect();
        let mut lines = vec![
            Line::raw(app.runner.dir.display().to_string()),
            Line::raw(format!(
                "Actor: {}  {}",
                if app.runner.actor.is_empty() {
                    "(unset)"
                } else {
                    &app.runner.actor
                },
                if app.watching {
                    "● LIVE"
                } else {
                    "○ manual"
                }
            )),
            Line::raw(counts.join("  ")),
        ];
        if let Some(w) = app.store.warnings.first() {
            lines.push(Line::styled(w.clone(), Style::default().fg(Color::Yellow)));
        }
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
        let b = block("2 Tickets", app.pane == Pane::Tickets);
        let inner = b.inner(left[1]);
        f.render_widget(b, left[1]);
        if inner.height > 0 {
            let chunks = split(
                inner,
                Direction::Vertical,
                [Constraint::Length(1), Constraint::Min(0)],
            );
            let names = if inner.width >= 42 {
                ["Ready", "Active", "Blocked", "All", "Closed"]
            } else if inner.width >= 26 {
                ["Rdy", "Act", "Blk", "All", "Done"]
            } else {
                ["R", "I", "B", "A", "C"]
            };
            let active = Tab::ALL.iter().position(|t| *t == app.tab).unwrap_or(0);
            f.render_widget(
                Paragraph::new(tabs(chunks[0], &names, active, &mut app.tab_hits)),
                chunks[0],
            );
            let rows = chunks[1].height as usize;
            let visible = app.visible();
            let offset = app
                .ticket_offset
                .min(visible.len().saturating_sub(rows.max(1)));
            let offset = if app.index < offset {
                app.index
            } else if app.index >= offset + rows.max(1) {
                app.index + 1 - rows.max(1)
            } else {
                offset
            };
            let lines: Vec<_> = visible
                .iter()
                .enumerate()
                .skip(offset)
                .take(rows)
                .map(|(i, t)| {
                    let unresolved = app.store.unresolved(t);
                    let indicator = if unresolved.is_empty() {
                        t.owner().to_owned()
                    } else {
                        format!(" ←{}", unresolved.join(","))
                    };
                    selected(
                        Line::from(vec![
                            Span::styled(
                                format!("P{} ", t.priority()),
                                Style::default().fg(if t.priority() <= 1 {
                                    Color::Red
                                } else {
                                    Color::Yellow
                                }),
                            ),
                            Span::styled(
                                format!("{} ", t.meta.kind.chars().next().unwrap_or('?')),
                                Style::default().fg(status(&t.meta.status)),
                            ),
                            Span::raw(format!("{} ", t.meta.id)),
                            Span::styled(
                                if indicator.is_empty() {
                                    String::new()
                                } else {
                                    format!("[{indicator}] ")
                                },
                                Style::default().fg(Color::Yellow),
                            ),
                            Span::raw(t.title.clone()),
                        ]),
                        i == app.index,
                    )
                })
                .collect();
            app.ticket_offset = offset;
            f.render_widget(
                Paragraph::new(if lines.is_empty() {
                    vec![Line::raw("No matching tickets")]
                } else {
                    lines
                }),
                chunks[1],
            );
        }
        let b = block("3 Dependencies / links", app.pane == Pane::Relations);
        let inner = b.inner(left[2]);
        f.render_widget(b, left[2]);
        let relations = app.relations();
        let rows = inner.height as usize;
        let offset = app
            .relation_offset
            .min(relations.len().saturating_sub(rows.max(1)));
        let offset = if app.relation < offset {
            app.relation
        } else if app.relation >= offset + rows.max(1) {
            app.relation + 1 - rows.max(1)
        } else {
            offset
        };
        app.relation_offset = offset;
        let lines: Vec<_> = relations
            .iter()
            .enumerate()
            .skip(offset)
            .take(rows)
            .map(|(i, (kind, id))| {
                selected(
                    Line::styled(
                        format!("{kind}: {id}"),
                        Style::default().fg(status(
                            app.store
                                .tickets
                                .get(id)
                                .map(|t| t.meta.status.as_str())
                                .unwrap_or("missing"),
                        )),
                    ),
                    i == app.relation,
                )
            })
            .collect();
        f.render_widget(
            Paragraph::new(if lines.is_empty() {
                vec![Line::raw("No relationships")]
            } else {
                lines
            }),
            inner,
        );
        if app.log_visible {
            let b = block("4 Command log", app.pane == Pane::Log);
            let inner = b.inner(left[3]);
            f.render_widget(b, left[3]);
            let lines = app
                .runner
                .log
                .iter()
                .rev()
                .flat_map(|l| {
                    let mut v = vec![Line::styled(
                        format!(
                            "$ {} [{}]",
                            l.command,
                            l.exit.map_or("signal/error".into(), |n| n.to_string())
                        ),
                        Style::default().fg(if l.success { Color::Green } else { Color::Red }),
                    )];
                    v.extend(
                        l.stdout
                            .lines()
                            .chain(l.stderr.lines())
                            .map(|s| Line::raw(s.to_owned())),
                    );
                    v
                })
                .collect();
            body_scroll(f, inner, lines, &mut app.log_scroll);
        }
    }
    if columns[1].width > 0 {
        app.hitboxes[4] = columns[1];
        let b = block("5 Inspector", app.pane == Pane::Inspector);
        let inner = b.inner(columns[1]);
        f.render_widget(b, columns[1]);
        let chunks = split(
            inner,
            Direction::Vertical,
            [Constraint::Length(1), Constraint::Min(0)],
        );
        f.render_widget(
            Paragraph::new(tabs(
                chunks[0],
                &["Details", "Dep Tree", "Raw"],
                app.inspector,
                &mut app.tab_hits,
            )),
            chunks[0],
        );
        let lines = if let Some(t) = app.selected() {
            match app.inspector {
                1 => app
                    .store
                    .tree(&t.meta.id)
                    .into_iter()
                    .map(|(s, state)| Line::styled(s, Style::default().fg(status(&state))))
                    .collect(),
                2 => t.raw.lines().map(|l| Line::raw(l.to_owned())).collect(),
                _ => {
                    let mut lines = vec![
                        Line::styled(
                            format!(
                                "{}  ·  {}  ·  P{}  ·  {}",
                                t.meta.id,
                                t.meta.status,
                                t.priority(),
                                t.meta.kind
                            ),
                            Style::default()
                                .fg(status(&t.meta.status))
                                .add_modifier(Modifier::BOLD),
                        ),
                        Line::raw(format!(
                            "Owner: {}  Assignee: {}",
                            t.meta.owner.as_deref().unwrap_or("—"),
                            t.meta.assignee.as_deref().unwrap_or("—")
                        )),
                        Line::raw(format!(
                            "Created: {}  Tags: {}",
                            t.meta.created,
                            t.meta.tags.join(", ")
                        )),
                        Line::raw(format!(
                            "Parent: {}  External: {}",
                            t.meta.parent.as_deref().unwrap_or("—"),
                            t.meta.external_ref.as_deref().unwrap_or("—")
                        )),
                        Line::raw(""),
                    ];
                    lines.extend(body_lines(&t.body));
                    lines
                }
            }
        } else {
            vec![Line::raw("Select a ticket to inspect it.")]
        };
        body_scroll(f, chunks[1], lines, &mut app.scroll);
    }
    let hints = match app.pane {
        Pane::Relations => "Enter jump  d/D dep  L/u link",
        Pane::Inspector => "[ ] views  j/k scroll  e editor  a note",
        Pane::Log => "j/k scroll  @ hide",
        _ => "n new  c claim  x close  r release  o reopen  a note  d/D deps",
    };
    f.render_widget(
        Paragraph::new(vec![
            Line::styled(
                format!(" {hints}  / search  f filter  ? help  q quit"),
                Style::default().fg(Color::Gray),
            ),
            Line::styled(
                format!(
                    " {}  | {:?}  | /{}",
                    app.message, app.sort, app.filter.search
                ),
                Style::default().fg(Color::Yellow),
            ),
        ]),
        vertical[2],
    );
    if let Some(modal) = &app.modal {
        render_modal(f, app, modal);
    }
}
fn render_modal(f: &mut Frame, app: &App, modal: &Modal) {
    let (title, mut lines, focus) = match modal {
        Modal::Help(offset) => (
            "Keybindings",
            [
                "1–5 / h l / Tab: focus panes",
                "j k / arrows: move or scroll; g/G: ends",
                "[ ]: tabs; +/_: zoom left/right; @: log",
                "/: fuzzy search; f: filters; s: sort",
                "n: create; c: claim/start; x: close; r: release",
                "o: reopen; a: note; d/D: add/remove dependency",
                "L/u: link/unlink (if supported); e: editor",
                "A: actor; R: refresh; Enter: jump/inspect",
                "q/Ctrl-C: quit; Esc: cancel",
                "Form: Tab/↑↓ fields; Ctrl-U clears; Alt-Enter newline",
                "Enter on last field or Ctrl-Enter submits",
            ]
            .iter()
            .map(|s| Line::raw(*s))
            .collect::<Vec<_>>(),
            *offset,
        ),
        Modal::Editor(_) => (
            "Editor",
            vec![
                Line::raw(if app.runner.caps.edit {
                    "Run tk edit (uses tk's editing contract)."
                } else {
                    "This tk has no edit command. Direct edits bypass locks."
                }),
                Line::raw(if app.runner.caps.edit {
                    "Enter launches editor; Esc cancels."
                } else {
                    "Enter opens an isolated copy in $EDITOR; changes are discarded."
                }),
                Line::raw("Use a / d / D / L / u for safe ticket changes."),
            ],
            0,
        ),
        Modal::Search(_) => (
            "Live fuzzy search",
            vec![
                Line::styled(
                    format!("/{}▏", app.filter.search),
                    Style::default().fg(ACCENT),
                ),
                Line::raw("Enter accept · Esc restore"),
            ],
            0,
        ),
        Modal::Form(form) => {
            let lines = form
                .fields
                .iter()
                .enumerate()
                .map(|(i, (name, val))| {
                    selected(
                        Line::raw(format!(
                            "{name}: {}{}",
                            val.replace('\n', " ↵ "),
                            if i == form.selected { "▏" } else { "" }
                        )),
                        i == form.selected,
                    )
                })
                .collect();
            ("Ticket form", lines, form.selected)
        }
        Modal::Picker {
            kind,
            target,
            query,
            selected: index,
        } => {
            let mut lines = vec![Line::styled(
                format!("{:?} {target} /{query}▏", kind),
                Style::default().fg(ACCENT),
            )];
            lines.extend(
                app.picker_items(*kind, target, query)
                    .iter()
                    .enumerate()
                    .map(|(i, id)| {
                        selected(
                            Line::raw(format!(
                                "{} {}",
                                id,
                                app.store
                                    .tickets
                                    .get(id)
                                    .map(|t| t.title.as_str())
                                    .unwrap_or("(missing)")
                            )),
                            i == *index,
                        )
                    }),
            );
            ("Select ticket", lines, index + 1)
        }
    };
    let a = f.area();
    let width = a.width.saturating_sub(4).min(84);
    let height = (lines.len() as u16 + 4).min(a.height.saturating_sub(2));
    let area = Rect::new(
        a.x + (a.width - width) / 2,
        a.y + (a.height - height) / 2,
        width,
        height,
    );
    f.render_widget(Clear, area);
    let b = block(title, true);
    let inner = b.inner(area);
    f.render_widget(b, area);
    let max = inner.height.saturating_sub(1) as usize;
    let start = if matches!(modal, Modal::Help(_)) {
        focus.min(lines.len().saturating_sub(max))
    } else {
        focus.saturating_sub(max.saturating_sub(1))
    };
    lines = lines.into_iter().skip(start).take(max).collect();
    lines.push(Line::styled(
        "Enter confirm · Esc cancel",
        Style::default().fg(Color::Gray),
    ));
    f.render_widget(Paragraph::new(lines), inner);
}
