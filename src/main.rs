use clap::Parser;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyEventKind,
    },
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use lazytk::{
    app::{App, Effect, Form, FormKind, Modal},
    cli::Cli,
    tk::Runner,
    ui,
    watch::StoreWatch,
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{
    io::{self, Write},
    process::Command,
    time::Duration,
};
struct Screen;
impl Screen {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let screen = Self;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            EnableBracketedPaste
        )?;
        Ok(screen)
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            DisableBracketedPaste,
            LeaveAlternateScreen,
            crossterm::cursor::Show
        );
    }
}
fn run_editor(app: &mut App, id: &str) -> Result<(), String> {
    if app.runner.caps.edit {
        return app.runner.edit(id);
    }
    let t = app.store.tickets.get(id).ok_or("Ticket disappeared")?;
    let mut copy = tempfile::Builder::new()
        .suffix(".md")
        .tempfile()
        .map_err(|e| e.to_string())?;
    copy.write_all(t.raw.as_bytes())
        .map_err(|e| e.to_string())?;
    let editor = std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .unwrap_or_else(|_| "vi".into());
    let mut parts = editor.split_whitespace();
    let bin = parts.next().ok_or("EDITOR is empty")?;
    let status = Command::new(bin)
        .args(parts)
        .arg(copy.path())
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Editor: {status}"))
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let dir = cli.store()?;
    let actor = cli
        .actor
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_default();
    let runner = Runner::new(cli.tk_bin, dir.clone(), actor)?;
    let mut app = App::new(runner);
    let mut watch = match StoreWatch::new(&dir) {
        Ok(w) => {
            app.watching = true;
            Some(w)
        }
        Err(e) => {
            app.message = format!("Watch unavailable: {e}");
            None
        }
    };
    if app.runner.caps.ownership && app.runner.actor.trim().is_empty() {
        app.modal = Some(Modal::Form(Form {
            kind: FormKind::Actor,
            target: String::new(),
            fields: vec![("TASK_ACTOR", String::new())],
            selected: 0,
        }));
    }
    let mut screen = Screen::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    loop {
        if watch.as_mut().is_some_and(StoreWatch::changed) {
            app.reload();
        }
        terminal.draw(|f| ui::render(f, &mut app))?;
        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(key)
                    if key.kind == KeyEventKind::Press || key.kind == KeyEventKind::Repeat =>
                {
                    match app.key(key) {
                        Effect::Quit => break,
                        Effect::None => {}
                        Effect::Edit(id) => {
                            drop(screen);
                            app.message = match run_editor(&mut app, &id) {
                                Ok(()) => {
                                    if app.runner.caps.edit {
                                        "Editor finished".into()
                                    } else {
                                        "Isolated editor copy discarded".into()
                                    }
                                }
                                Err(e) => e,
                            };
                            screen = Screen::enter()?;
                            terminal.clear()?;
                            app.reload();
                        }
                    }
                }
                Event::Mouse(m) => app.mouse(m),
                Event::Paste(text) => app.paste(&text),
                _ => {}
            }
        }
    }
    Ok(())
}
