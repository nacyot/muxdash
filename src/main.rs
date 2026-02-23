mod app;
mod category;
mod config;
mod launcher;
mod search;
mod status;
mod tmux;
mod ui;

use app::{Action, App, Mode};
use clap::{Parser, Subcommand};
use config::Config;
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::ExecutableCommand;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io;
use std::time::Duration;
use tmux::RealTmuxClient;

#[derive(Parser)]
#[command(name = "muxdash", version, about = "tmux session dashboard")]
struct Cli {
    /// Filter by category prefix
    #[arg(long)]
    category: Option<String>,

    /// Run in standalone mode (fullscreen, no zellij)
    #[arg(long)]
    standalone: bool,

    /// Path to config file
    #[arg(long)]
    config: Option<String>,

    /// Internal flag: running inside zellij pane
    #[arg(long, hide = true)]
    inside: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate default config file
    Init,
    /// Install Claude Code hooks (hook script + settings.json)
    HookInstall {
        /// Path to .claude/settings.json (auto-detect if omitted)
        #[arg(long)]
        settings: Option<String>,
    },
    /// Show hook config JSON (for manual setup)
    HookConfig,
    /// Run as Claude Code hook (fast, no shell)
    Hook {
        /// Hook event name (e.g. UserPromptSubmit, Stop)
        event: String,
    },
}

fn run_tui(config: Config, category: Option<String>) -> io::Result<()> {
    enable_raw_mode()?;
    io::stdout().execute(EnterAlternateScreen)?;
    io::stdout().execute(EnableMouseCapture)?;

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;

    let tmux_client = RealTmuxClient::new();
    let mut app = App::new(tmux_client, config, category);

    loop {
        terminal.draw(|f| ui::draw(f, &app))?;

        // Poll for events with timeout for auto-refresh
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                // Clear status message on any key
                app.status_message = None;

                let action = if app.search.active {
                    handle_search_key(&mut app, key.code, key.modifiers)
                } else {
                    match &app.mode {
                        Mode::Normal => handle_normal_key(&mut app, key.code, key.modifiers),
                        Mode::Help => handle_help_key(&mut app, key.code),
                        Mode::ConfirmKill(_) => handle_confirm_key(&mut app, key.code),
                        Mode::CreateSession => handle_input_key(&mut app, key.code, |a| {
                            a.confirm_create_session();
                        }),
                        Mode::RenameSession(_) => handle_input_key(&mut app, key.code, |a| {
                            a.confirm_rename_session();
                        }),
                    }
                };

                match action {
                    Action::Quit => break,
                    Action::FocusTmux => {
                        app.focus_tmux_pane();
                    }
                    Action::None => {}
                }
            }
        }

        // Auto-refresh
        if app.should_refresh() {
            app.refresh_sessions();
        }
    }

    disable_raw_mode()?;
    io::stdout().execute(DisableMouseCapture)?;
    io::stdout().execute(LeaveAlternateScreen)?;
    Ok(())
}

/// Map Korean jamo (2벌식 on Dvorak) back to ASCII for shortcut keys.
fn normalize_korean(code: KeyCode) -> KeyCode {
    match code {
        KeyCode::Char(c) => KeyCode::Char(match c {
            'ㅌ' => 'q', 'ㅐ' => 'r', 'ㅑ' => 'c', 'ㅠ' => 'x',
            'ㅅ' => 'y', 'ㅣ' => 'n',
            'ㅒ' => 'R', 'ㅆ' => 'Y',
            _ => c,
        }),
        other => other,
    }
}

fn handle_normal_key<T: tmux::TmuxClient>(app: &mut App<T>, code: KeyCode, modifiers: KeyModifiers) -> Action {
    let code = normalize_korean(code);
    // Ctrl+X: quit
    if modifiers.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('x') {
        return app.handle_quit();
    }
    match code {
        KeyCode::Up => {
            app.move_up();
            Action::None
        }
        KeyCode::Down => {
            app.move_down();
            Action::None
        }
        KeyCode::Enter => app.handle_enter(),
        KeyCode::Char('/') => {
            app.enter_search();
            Action::None
        }
        KeyCode::Tab => {
            app.toggle_collapse();
            Action::None
        }
        KeyCode::Left => {
            app.handle_arrow(app::ArrowDir::Left);
            Action::None
        }
        KeyCode::Right => {
            app.handle_arrow(app::ArrowDir::Right);
            Action::None
        }
        KeyCode::Char('r') => {
            app.refresh_sessions();
            app.status_message = Some("Refreshed".to_string());
            Action::None
        }
        KeyCode::Char('c') => {
            app.enter_create_session();
            Action::None
        }
        KeyCode::Char('x') => {
            app.enter_kill_session();
            Action::None
        }
        KeyCode::Char('R') => {
            app.enter_rename_session();
            Action::None
        }
        KeyCode::Char('?') => {
            app.mode = Mode::Help;
            Action::None
        }
        KeyCode::Esc => {
            app.handle_esc();
            Action::None
        }
        _ => Action::None,
    }
}

fn handle_search_key<T: tmux::TmuxClient>(
    app: &mut App<T>,
    code: KeyCode,
    _modifiers: KeyModifiers,
) -> Action {
    match code {
        KeyCode::Esc => {
            app.handle_esc();
            Action::None
        }
        KeyCode::Enter => {
            let action = app.handle_enter();
            if action == Action::FocusTmux {
                app.exit_search();
            }
            action
        }
        KeyCode::Up => {
            app.move_up();
            Action::None
        }
        KeyCode::Down => {
            app.move_down();
            Action::None
        }
        KeyCode::Backspace => {
            app.search_backspace();
            Action::None
        }
        KeyCode::Char(c) => {
            app.search_input(c);
            Action::None
        }
        _ => Action::None,
    }
}

fn handle_help_key<T: tmux::TmuxClient>(app: &mut App<T>, code: KeyCode) -> Action {
    match code {
        KeyCode::Esc | KeyCode::Char('?') => {
            app.mode = Mode::Normal;
            Action::None
        }
        _ => Action::None,
    }
}

fn handle_confirm_key<T: tmux::TmuxClient>(app: &mut App<T>, code: KeyCode) -> Action {
    let code = normalize_korean(code);
    match code {
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            app.confirm_kill_session();
            Action::None
        }
        KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
            app.mode = Mode::Normal;
            Action::None
        }
        _ => Action::None,
    }
}

fn handle_input_key<T: tmux::TmuxClient>(
    app: &mut App<T>,
    code: KeyCode,
    on_confirm: impl FnOnce(&mut App<T>),
) -> Action {
    match code {
        KeyCode::Esc => {
            app.mode = Mode::Normal;
            Action::None
        }
        KeyCode::Enter => {
            on_confirm(app);
            Action::None
        }
        KeyCode::Backspace => {
            app.input_buffer.pop();
            Action::None
        }
        KeyCode::Char(c) => {
            app.input_buffer.push(c);
            Action::None
        }
        _ => Action::None,
    }
}

fn main() {
    let cli = Cli::parse();

    // Handle subcommands
    match &cli.command {
        Some(Commands::Init) => {
            match Config::init_default_config() {
                Ok(path) => println!("Created config: {}", path.display()),
                Err(e) => {
                    eprintln!("Error: {e}");
                    std::process::exit(1);
                }
            }
            return;
        }
        Some(Commands::HookInstall { settings }) => {
            let muxdash_bin = std::env::current_exe()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| "muxdash".to_string());
            let hook_cmd = format!("{muxdash_bin} hook");

            let settings_path = settings
                .as_ref()
                .map(std::path::PathBuf::from)
                .or_else(status::default_settings_path);

            match settings_path {
                Some(path) => {
                    match status::merge_hooks_into_settings(&path, &hook_cmd) {
                        Ok(()) => println!("Updated settings: {}", path.display()),
                        Err(e) => {
                            eprintln!("Failed to update settings: {e}");
                            std::process::exit(1);
                        }
                    }
                }
                None => {
                    eprintln!("Could not detect settings.json path. Use --settings <path>");
                    std::process::exit(1);
                }
            }
            return;
        }
        Some(Commands::HookConfig) => {
            let muxdash_bin = std::env::current_exe()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| "muxdash".to_string());
            println!("Add this to ~/.claude/settings.json:\n");
            println!("{}", status::hook_settings_json(&format!("{muxdash_bin} hook")));
            return;
        }
        Some(Commands::Hook { event }) => {
            if let Err(e) = status::run_hook(event) {
                eprintln!("hook error: {e}");
                std::process::exit(1);
            }
            return;
        }
        None => {}
    }

    let config = Config::load(cli.config.as_deref());

    // If --inside or --standalone, run TUI directly
    if cli.inside || cli.standalone {
        if let Err(e) = run_tui(config, cli.category) {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
        return;
    }

    // If already inside zellij, run TUI directly
    if launcher::is_inside_zellij() {
        if let Err(e) = run_tui(config, cli.category) {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
        return;
    }

    // Otherwise, launch zellij with our layout
    let mut extra_args = Vec::new();
    if let Some(ref cat) = cli.category {
        extra_args.push("--category".to_string());
        extra_args.push(cat.clone());
    }
    if let Some(ref cfg_path) = cli.config {
        extra_args.push("--config".to_string());
        extra_args.push(cfg_path.clone());
    }

    if let Err(e) = launcher::launch_zellij([35, 65], &extra_args) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

