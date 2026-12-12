use crate::{
    model::{fuzzy, Filter, Sort, StoreSnapshot, Tab, Ticket},
    tk::{Action, Create, Runner},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Store,
    Tickets,
    Relations,
    Log,
    Inspector,
}
impl Pane {
    pub const ALL: [Self; 5] = [
        Self::Store,
        Self::Tickets,
        Self::Relations,
        Self::Log,
        Self::Inspector,
    ];
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormKind {
    Create,
    Close,
    Release,
    Note,
    Actor,
    Filters,
}
#[derive(Debug)]
pub struct Form {
    pub kind: FormKind,
    pub target: String,
    pub fields: Vec<(&'static str, String)>,
    pub selected: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickKind {
    Dep,
    Undep,
    Link,
    Unlink,
}
#[derive(Debug)]
pub enum Modal {
    Form(Form),
    Picker {
        kind: PickKind,
        target: String,
        query: String,
        selected: usize,
    },
    Search(String),
    Help(usize),
    Editor(String),
}
#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Quit,
    Edit(String),
}
pub struct App {
    pub runner: Runner,
    pub store: StoreSnapshot,
    pub pane: Pane,
    pub tab: Tab,
    pub inspector: usize,
    pub filter: Filter,
    pub sort: Sort,
    pub index: usize,
    pub relation: usize,
    pub scroll: u16,
    pub log_scroll: u16,
    pub log_visible: bool,
    pub zoom: i8,
    pub modal: Option<Modal>,
    pub message: String,
    pub watching: bool,
    pub hitboxes: [Rect; 5],
    pub tab_hits: Vec<(Rect, usize)>,
    pub ticket_offset: usize,
    pub relation_offset: usize,
}
impl App {
    pub fn new(runner: Runner) -> Self {
        let store = StoreSnapshot::load(&runner.dir);
        Self {
            runner,
            store,
            pane: Pane::Tickets,
            tab: Tab::Ready,
            inspector: 0,
            filter: Filter::default(),
            sort: Sort::Priority,
            index: 0,
            relation: 0,
            scroll: 0,
            log_scroll: 0,
            log_visible: false,
            zoom: 0,
            modal: None,
            message: String::new(),
            watching: false,
            hitboxes: [Rect::default(); 5],
            tab_hits: Vec::new(),
            ticket_offset: 0,
            relation_offset: 0,
        }
    }
    pub fn visible(&self) -> Vec<&Ticket> {
        let mut tickets: Vec<_> = self
            .store
            .tickets
            .values()
            .filter(|t| {
                self.tab.matches(&self.store, t) && self.filter.matches(t, &self.runner.actor)
            })
            .collect();
        tickets.sort_by(|a, b| {
            match self.sort {
                Sort::Priority => a
                    .priority()
                    .cmp(&b.priority())
                    .then_with(|| a.meta.created.cmp(&b.meta.created)),
                Sort::Created => a.meta.created.cmp(&b.meta.created),
                Sort::Id => a.meta.id.cmp(&b.meta.id),
                Sort::Status => a.meta.status.cmp(&b.meta.status),
            }
            .then_with(|| a.meta.id.cmp(&b.meta.id))
        });
        tickets
    }
    pub fn selected(&self) -> Option<&Ticket> {
        self.visible().get(self.index).copied()
    }
    pub fn selected_id(&self) -> Option<String> {
        self.selected().map(|t| t.meta.id.clone())
    }
    pub fn relations(&self) -> Vec<(String, String)> {
        self.selected()
            .map(|t| self.store.relations(t))
            .unwrap_or_default()
    }
    pub fn reload(&mut self) {
        let id = self.selected_id();
        self.store = StoreSnapshot::load(&self.runner.dir);
        if let Some(id) = id {
            if let Some(index) = self.visible().iter().position(|t| t.meta.id == id) {
                self.index = index;
            }
        }
        self.clamp();
    }
    fn clamp(&mut self) {
        self.index = self.index.min(self.visible().len().saturating_sub(1));
        self.relation = self.relation.min(self.relations().len().saturating_sub(1));
    }
    fn reset_selection(&mut self) {
        self.index = 0;
        self.relation = 0;
        self.scroll = 0;
        self.ticket_offset = 0;
        self.relation_offset = 0;
    }
    fn set_tab(&mut self, n: usize) {
        self.tab = Tab::ALL[n % 5];
        self.reset_selection();
    }
    fn focus(&mut self, pane: Pane) {
        self.pane = pane;
        if pane == Pane::Log {
            self.log_visible = true;
        }
        if self.zoom < 0 && pane != Pane::Inspector {
            self.zoom = 0;
        }
        if self.zoom > 0 && pane == Pane::Inspector {
            self.zoom = 0;
        }
    }
    fn switch_pane(&mut self, delta: isize) {
        let i = Pane::ALL.iter().position(|p| *p == self.pane).unwrap_or(0);
        self.focus(Pane::ALL[(i as isize + delta).rem_euclid(5) as usize]);
    }
    fn move_by(&mut self, delta: isize) {
        match self.pane {
            Pane::Tickets => {
                self.index = self.index.saturating_add_signed(delta);
                self.relation = 0;
                self.scroll = 0;
                self.relation_offset = 0;
            }
            Pane::Relations => self.relation = self.relation.saturating_add_signed(delta),
            Pane::Inspector => {
                self.scroll = (self.scroll as usize)
                    .saturating_add_signed(delta)
                    .min(u16::MAX as usize) as u16
            }
            Pane::Log => {
                self.log_scroll = (self.log_scroll as usize)
                    .saturating_add_signed(delta)
                    .min(u16::MAX as usize) as u16
            }
            Pane::Store => {}
        }
        self.clamp();
    }
    fn jump(&mut self) {
        if let Some((_, id)) = self.relations().get(self.relation).cloned() {
            if self.store.tickets.contains_key(&id) {
                self.filter = Filter::default();
                self.set_tab(3);
                self.index = self
                    .visible()
                    .iter()
                    .position(|t| t.meta.id == id)
                    .unwrap_or(0);
                self.focus(Pane::Tickets);
            } else {
                self.message = format!("Missing ticket {id}");
            }
        }
    }
    pub fn action(&mut self, action: Action) {
        self.message = match self.runner.execute(action) {
            Ok(()) => "tk: success".into(),
            Err(e) => e,
        };
        self.reload();
        self.log_scroll = 0;
    }
    fn form(&mut self, kind: FormKind, target: String, fields: Vec<(&'static str, String)>) {
        self.modal = Some(Modal::Form(Form {
            kind,
            target,
            fields,
            selected: 0,
        }));
    }
    fn single(&mut self, kind: FormKind, target: String, label: &'static str) {
        self.form(kind, target, vec![(label, String::new())]);
    }
    pub fn picker_items(&self, kind: PickKind, target: &str, query: &str) -> Vec<String> {
        let Some(t) = self.store.tickets.get(target) else {
            return vec![];
        };
        let candidates: Vec<String> = match kind {
            PickKind::Undep => t.meta.deps.clone(),
            PickKind::Unlink => t.meta.links.clone(),
            _ => self
                .store
                .tickets
                .keys()
                .filter(|id| {
                    id.as_str() != target
                        && (if kind == PickKind::Dep {
                            !t.meta.deps.contains(id)
                        } else {
                            !t.meta.links.contains(id)
                        })
                })
                .cloned()
                .collect(),
        };
        candidates
            .into_iter()
            .filter(|id| {
                fuzzy(
                    query,
                    &format!(
                        "{} {}",
                        id,
                        self.store
                            .tickets
                            .get(id)
                            .map(|t| t.title.as_str())
                            .unwrap_or("")
                    ),
                )
            })
            .collect()
    }
    fn submit(&mut self, f: Form) {
        let values: Vec<String> = f.fields.into_iter().map(|(_, v)| v).collect();
        let value = |i: usize| values.get(i).cloned().unwrap_or_default();
        match f.kind {
            FormKind::Create => self.action(Action::Create(Create {
                title: value(0),
                kind: value(1),
                priority: value(2),
                tags: value(3),
                parent: value(4),
                description: value(5),
                design: value(6),
                acceptance: value(7),
                assignee: value(8),
                external_ref: value(9),
            })),
            FormKind::Close => self.action(Action::Close(f.target, value(0))),
            FormKind::Release => self.action(Action::Release(f.target, value(0))),
            FormKind::Note => self.action(Action::Note(f.target, value(0))),
            FormKind::Actor => {
                self.runner.actor = value(0).trim().into();
                self.message = format!("Actor: {}", self.runner.actor);
                self.clamp();
            }
            FormKind::Filters => {
                self.filter.status = value(0);
                if !self.filter.status.is_empty() {
                    self.tab = Tab::All;
                }
                self.filter.kind = value(1);
                self.filter.priority = value(2);
                self.filter.tag = value(3);
                self.filter.owner = value(4);
                self.reset_selection();
            }
        }
    }
    fn modal_key(&mut self, key: KeyEvent) -> Effect {
        let Some(mut modal) = self.modal.take() else {
            return Effect::None;
        };
        if key.code == KeyCode::Esc {
            if let Modal::Search(old) = modal {
                self.filter.search = old;
                self.reset_selection();
            }
            return Effect::None;
        }
        match &mut modal {
            Modal::Help(offset) => {
                if matches!(key.code, KeyCode::Enter | KeyCode::Char('?')) {
                    return Effect::None;
                }
                match key.code {
                    KeyCode::Down | KeyCode::Char('j') => *offset = (*offset + 1).min(10),
                    KeyCode::Up | KeyCode::Char('k') => *offset = offset.saturating_sub(1),
                    _ => {}
                }
            }
            Modal::Editor(id) => {
                if key.code == KeyCode::Enter {
                    return Effect::Edit(id.clone());
                }
            }
            Modal::Search(_) => match key.code {
                KeyCode::Enter => return Effect::None,
                KeyCode::Backspace => {
                    self.filter.search.pop();
                    self.reset_selection();
                }
                KeyCode::Char(c) => {
                    self.filter.search.push(c);
                    self.reset_selection();
                }
                _ => {}
            },
            Modal::Form(f) => match key.code {
                KeyCode::Enter if key.modifiers.contains(KeyModifiers::ALT) => {
                    f.fields[f.selected].1.push('\n')
                }
                KeyCode::Enter => {
                    if f.selected + 1 == f.fields.len()
                        || key.modifiers.contains(KeyModifiers::CONTROL)
                    {
                        if let Modal::Form(f) = modal {
                            self.submit(f);
                        }
                        return Effect::None;
                    }
                    f.selected += 1;
                }
                KeyCode::Tab | KeyCode::Down => f.selected = (f.selected + 1) % f.fields.len(),
                KeyCode::BackTab | KeyCode::Up => {
                    f.selected = (f.selected + f.fields.len() - 1) % f.fields.len()
                }
                KeyCode::Backspace => {
                    f.fields[f.selected].1.pop();
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    f.fields[f.selected].1.clear()
                }
                KeyCode::Char(c) => f.fields[f.selected].1.push(c),
                _ => {}
            },
            Modal::Picker {
                kind,
                target,
                query,
                selected,
            } => {
                match key.code {
                    KeyCode::Down | KeyCode::Tab => *selected += 1,
                    KeyCode::Up | KeyCode::BackTab => *selected = selected.saturating_sub(1),
                    KeyCode::Backspace => {
                        query.pop();
                        *selected = 0;
                    }
                    KeyCode::Char(c) => {
                        query.push(c);
                        *selected = 0;
                    }
                    KeyCode::Enter => {
                        if let Some(id) = self
                            .picker_items(*kind, target, query)
                            .get(*selected)
                            .cloned()
                        {
                            let t = target.clone();
                            self.action(match kind {
                                PickKind::Dep => Action::Dep(t, id),
                                PickKind::Undep => Action::Undep(t, id),
                                PickKind::Link => Action::Link(t, id),
                                PickKind::Unlink => Action::Unlink(t, id),
                            });
                            return Effect::None;
                        }
                    }
                    _ => {}
                }
                *selected = (*selected).min(
                    self.picker_items(*kind, target, query)
                        .len()
                        .saturating_sub(1),
                );
            }
        }
        self.modal = Some(modal);
        Effect::None
    }
    pub fn key(&mut self, key: KeyEvent) -> Effect {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Effect::Quit;
        }
        if self.modal.is_some() {
            return self.modal_key(key);
        }
        let id = self.selected_id();
        match key.code {
            KeyCode::Char('q') => return Effect::Quit,
            KeyCode::Char('j') | KeyCode::Down => self.move_by(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_by(-1),
            KeyCode::PageDown => self.move_by(10),
            KeyCode::PageUp => self.move_by(-10),
            KeyCode::Char('g') | KeyCode::Home => self.move_by(-isize::MAX),
            KeyCode::Char('G') | KeyCode::End => self.move_by(isize::MAX),
            KeyCode::Char('h') | KeyCode::Left | KeyCode::BackTab => self.switch_pane(-1),
            KeyCode::Char('l') | KeyCode::Right | KeyCode::Tab => self.switch_pane(1),
            KeyCode::Char(c @ '1'..='5') => self.focus(Pane::ALL[(c as u8 - b'1') as usize]),
            KeyCode::Char(c @ ('[' | ']')) => {
                let d = if c == '[' { -1 } else { 1 };
                if self.pane == Pane::Inspector {
                    self.inspector = (self.inspector as isize + d).rem_euclid(3) as usize;
                    self.scroll = 0;
                } else {
                    let n = Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or(0);
                    self.set_tab((n as isize + d).rem_euclid(5) as usize);
                }
            }
            KeyCode::Char('+') => self.zoom = (self.zoom + 1).min(1),
            KeyCode::Char('_') => self.zoom = (self.zoom - 1).max(-1),
            KeyCode::Char('@') => {
                self.log_visible = !self.log_visible;
                if !self.log_visible && self.pane == Pane::Log {
                    self.pane = Pane::Tickets;
                }
            }
            KeyCode::Char('R') => {
                self.reload();
                self.message = "Refreshed".into();
            }
            KeyCode::Char('s') => {
                let selected = self.selected_id();
                self.sort = self.sort.next();
                if let Some(id) = selected {
                    self.index = self
                        .visible()
                        .iter()
                        .position(|t| t.meta.id == id)
                        .unwrap_or(0);
                }
            }
            KeyCode::Char('/') => self.modal = Some(Modal::Search(self.filter.search.clone())),
            KeyCode::Char('f') => self.form(
                FormKind::Filters,
                String::new(),
                vec![
                    ("Status", self.filter.status.clone()),
                    ("Type", self.filter.kind.clone()),
                    ("Priority", self.filter.priority.clone()),
                    ("Tag", self.filter.tag.clone()),
                    ("Owner (@me)", self.filter.owner.clone()),
                ],
            ),
            KeyCode::Char('A') => self.form(
                FormKind::Actor,
                String::new(),
                vec![("TASK_ACTOR", self.runner.actor.clone())],
            ),
            KeyCode::Char('?') => self.modal = Some(Modal::Help(0)),
            KeyCode::Char('n') => self.form(
                FormKind::Create,
                String::new(),
                vec![
                    ("Title", String::new()),
                    ("Type", "task".into()),
                    ("Priority", "2".into()),
                    ("Tags", String::new()),
                    ("Parent", String::new()),
                    ("Description", String::new()),
                    ("Design", String::new()),
                    ("Acceptance", String::new()),
                    ("Assignee", String::new()),
                    ("External ref", String::new()),
                ],
            ),
            KeyCode::Enter if self.pane == Pane::Relations => self.jump(),
            KeyCode::Enter if self.pane == Pane::Tickets => self.focus(Pane::Inspector),
            KeyCode::Char(c) if "cxroadDeLu".contains(c) => {
                if let Some(id) = id {
                    match c {
                        'c' => self.action(Action::Claim(id)),
                        'x' => self.single(FormKind::Close, id, "Verification evidence"),
                        'r' => self.single(FormKind::Release, id, "Release reason"),
                        'o' => self.action(Action::Reopen(id)),
                        'a' => self.single(FormKind::Note, id, "Note"),
                        'e' => self.modal = Some(Modal::Editor(id)),
                        'd' | 'D' | 'L' | 'u' => {
                            self.modal = Some(Modal::Picker {
                                kind: match c {
                                    'd' => PickKind::Dep,
                                    'D' => PickKind::Undep,
                                    'L' => PickKind::Link,
                                    _ => PickKind::Unlink,
                                },
                                target: id,
                                query: String::new(),
                                selected: 0,
                            })
                        }
                        _ => {}
                    }
                } else {
                    self.message = "No ticket selected".into();
                }
            }
            _ => {}
        }
        Effect::None
    }
    pub fn paste(&mut self, text: &str) {
        match &mut self.modal {
            Some(Modal::Form(form)) => form.fields[form.selected].1.push_str(text),
            Some(Modal::Search(_)) => {
                self.filter.search.push_str(text);
                self.reset_selection();
            }
            Some(Modal::Picker {
                query, selected, ..
            }) => {
                query.push_str(text);
                *selected = 0;
            }
            _ => {}
        }
    }
    pub fn mouse(&mut self, m: MouseEvent) {
        if self.modal.is_some()
            || !matches!(
                m.kind,
                MouseEventKind::Down(MouseButton::Left)
                    | MouseEventKind::ScrollDown
                    | MouseEventKind::ScrollUp
            )
        {
            return;
        }
        let contains =
            |r: Rect| m.column >= r.x && m.column < r.right() && m.row >= r.y && m.row < r.bottom();
        if let Some((i, _)) = self
            .hitboxes
            .iter()
            .enumerate()
            .find(|(_, r)| contains(**r))
        {
            let pane = Pane::ALL[i];
            self.focus(pane);
            match m.kind {
                MouseEventKind::ScrollDown => self.move_by(3),
                MouseEventKind::ScrollUp => self.move_by(-3),
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some((_, n)) = self.tab_hits.iter().find(|(r, _)| contains(*r)) {
                        let n = *n;
                        if pane == Pane::Tickets {
                            self.set_tab(n);
                        } else if pane == Pane::Inspector {
                            self.inspector = n;
                            self.scroll = 0;
                        }
                        return;
                    }
                    let row = m.row.saturating_sub(self.hitboxes[i].y);
                    if pane == Pane::Tickets && row >= 2 {
                        self.index = self.ticket_offset + row as usize - 2;
                        self.relation = 0;
                        self.scroll = 0;
                    }
                    if pane == Pane::Relations && row >= 1 {
                        self.relation = self.relation_offset + row as usize - 1;
                    }
                    self.clamp();
                }
                _ => {}
            }
        }
    }
}
