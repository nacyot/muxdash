use muxdash::app::App;
use muxdash::config::Config;
use muxdash::tmux::{FakeTmuxClient, Session};
use muxdash::ui;
use ratatui::backend::TestBackend;
use ratatui::Terminal;

fn make_sessions() -> Vec<Session> {
    vec![
        Session {
            id: "$1".to_string(),
            name: "bookalpi-web".to_string(),
            attached: true,
            windows: 2,
        },
        Session {
            id: "$2".to_string(),
            name: "bookalpi-api".to_string(),
            attached: false,
            windows: 1,
        },
        Session {
            id: "$3".to_string(),
            name: "homelab-nas".to_string(),
            attached: false,
            windows: 3,
        },
        Session {
            id: "$4".to_string(),
            name: "work".to_string(),
            attached: false,
            windows: 1,
        },
    ]
}

fn make_app(sessions: Vec<Session>) -> App<FakeTmuxClient> {
    let fake = FakeTmuxClient::new(sessions).with_capture("$ echo hello\nhello\n$ ");
    App::new(fake, Config::default(), None)
}

fn render_to_string(app: &App<FakeTmuxClient>, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| ui::draw(f, app))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();

    let mut output = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            let cell = &buffer[(x, y)];
            output.push_str(cell.symbol());
        }
        output.push('\n');
    }
    output
}

#[test]
fn test_snapshot_normal_view() {
    let app = make_app(make_sessions());
    let output = render_to_string(&app, 50, 20);
    insta::assert_snapshot!("normal_view", output);
}

#[test]
fn test_snapshot_search_mode() {
    let mut app = make_app(make_sessions());
    app.enter_search();
    app.search_input('b');
    let output = render_to_string(&app, 50, 20);
    insta::assert_snapshot!("search_mode", output);
}

#[test]
fn test_snapshot_collapsed_category() {
    let mut app = make_app(make_sessions());
    // First item is bookalpi category header, collapse it
    app.toggle_collapse();
    let output = render_to_string(&app, 50, 20);
    insta::assert_snapshot!("collapsed_category", output);
}

#[test]
fn test_snapshot_help_popup() {
    let mut app = make_app(make_sessions());
    app.mode = muxdash::app::Mode::Help;
    let output = render_to_string(&app, 60, 20);
    insta::assert_snapshot!("help_popup", output);
}

#[test]
fn test_snapshot_confirm_kill() {
    let mut app = make_app(make_sessions());
    app.mode = muxdash::app::Mode::ConfirmKill(vec!["bookalpi-web".to_string()]);
    let output = render_to_string(&app, 50, 20);
    insta::assert_snapshot!("confirm_kill", output);
}

#[test]
fn test_snapshot_empty_sessions() {
    let app = make_app(vec![]);
    let output = render_to_string(&app, 50, 15);
    insta::assert_snapshot!("empty_sessions", output);
}

#[test]
fn test_snapshot_create_session() {
    let mut app = make_app(make_sessions());
    app.mode = muxdash::app::Mode::CreateSession;
    app.input_buffer = "new-project".to_string();
    let output = render_to_string(&app, 50, 20);
    insta::assert_snapshot!("create_session", output);
}

#[test]
fn test_snapshot_selected_session() {
    let mut app = make_app(make_sessions());
    app.move_down(); // select first session
    app.move_down(); // select second session
    let output = render_to_string(&app, 50, 20);
    insta::assert_snapshot!("selected_session", output);
}
