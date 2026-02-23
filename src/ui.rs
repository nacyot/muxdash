use crate::app::{App, Mode, VisibleItem};
use crate::status::ClaudeStatus;
use crate::tmux::TmuxClient;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

const COLOR_HEADER: Color = Color::Cyan;
const COLOR_ATTACHED: Color = Color::Green;
const COLOR_DETACHED: Color = Color::White;
const COLOR_CATEGORY: Color = Color::Magenta;
const COLOR_PREVIEW: Color = Color::Yellow;
const COLOR_SEARCH: Color = Color::Cyan;
const COLOR_DANGER: Color = Color::Red;
const COLOR_WORKING: Color = Color::Yellow;
const COLOR_DONE: Color = Color::Green;
const COLOR_WAITING: Color = Color::Cyan;

pub fn draw<T: TmuxClient>(f: &mut Frame, app: &App<T>) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // header
            Constraint::Min(5),   // main content
            Constraint::Length(1), // footer
        ])
        .split(f.area());

    draw_header(f, app, chunks[0]);
    draw_main(f, app, chunks[1]);
    draw_footer(f, app, chunks[2]);

    // Overlays
    match &app.mode {
        Mode::Help => draw_help_popup(f),
        Mode::ConfirmKill(names) => draw_confirm_popup(f, names),
        Mode::CreateSession => draw_input_popup(f, "New Session", &app.input_buffer),
        Mode::RenameSession(old) => {
            draw_input_popup(f, &format!("Rename: {old}"), &app.input_buffer)
        }
        _ => {}
    }
}

fn draw_header<T: TmuxClient>(f: &mut Frame, app: &App<T>, area: Rect) {
    let title = if let Some(ref cat) = app.focused_category {
        format!(" muxdash [{cat}]")
    } else {
        " muxdash".to_string()
    };
    let legend = "*work ?wait +done ";
    let width = area.width as usize;
    let pad = width.saturating_sub(title.len() + legend.len());
    let line = format!("{title}{blank:pad$}{legend}", blank = "");
    let header = Paragraph::new(line).style(
        Style::default()
            .fg(Color::Black)
            .bg(COLOR_HEADER)
            .add_modifier(Modifier::BOLD),
    );
    f.render_widget(header, area);
}

fn draw_main<T: TmuxClient>(f: &mut Frame, app: &App<T>, area: Rect) {
    let has_search = app.search.active;
    let constraints = if has_search {
        vec![
            Constraint::Length(1),  // search bar
            Constraint::Min(3),    // session list
            Constraint::Min(5),    // preview
        ]
    } else {
        vec![
            Constraint::Min(3),    // session list
            Constraint::Min(5),    // preview
        ]
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    let mut idx = 0;

    if has_search {
        draw_search_bar(f, app, chunks[idx]);
        idx += 1;
    }

    draw_session_list(f, app, chunks[idx]);
    idx += 1;

    draw_preview(f, app, chunks[idx]);
}

fn draw_search_bar<T: TmuxClient>(f: &mut Frame, app: &App<T>, area: Rect) {
    let count = app.search_display_count();
    let text = format!(" / {}▏  {}", app.search.query, count);
    let bar = Paragraph::new(text).style(
        Style::default()
            .fg(COLOR_SEARCH)
            .add_modifier(Modifier::BOLD),
    );
    f.render_widget(bar, area);
}

fn draw_session_list<T: TmuxClient>(f: &mut Frame, app: &App<T>, area: Rect) {
    let block = Block::default()
        .borders(Borders::TOP)
        .title(" Sessions ")
        .style(Style::default());

    let inner = block.inner(area);
    f.render_widget(block, area);

    if app.visible_items.is_empty() {
        let empty = Paragraph::new(" (no sessions)")
            .style(Style::default().fg(Color::DarkGray));
        f.render_widget(empty, inner);
        return;
    }

    let items: Vec<Line> = app
        .visible_items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let selected = i == app.selected;
            match item {
                VisibleItem::CategoryHeader {
                    label,
                    count,
                    collapsed,
                    key,
                    ..
                } => {
                    let focused = app.focused_category.as_deref() == Some(key);
                    let arrow = if *collapsed { "▸" } else { "▾" };
                    let marker = if focused { " <<" } else { "" };
                    let text = format!(" {arrow} {label} ({count}){marker}");
                    let style = if selected {
                        Style::default()
                            .fg(COLOR_CATEGORY)
                            .add_modifier(Modifier::BOLD | Modifier::REVERSED)
                    } else if focused {
                        Style::default()
                            .fg(COLOR_CATEGORY)
                            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                    } else {
                        Style::default()
                            .fg(COLOR_CATEGORY)
                            .add_modifier(Modifier::BOLD)
                    };
                    Line::from(Span::styled(text, style))
                }
                VisibleItem::SessionEntry { session } => {
                    let icon = if session.attached { "●" } else { "○" };
                    let color = if session.attached {
                        COLOR_ATTACHED
                    } else {
                        COLOR_DETACHED
                    };
                    let claude = app.session_claude_status(&session.name);
                    let claude_icon = claude.icon();
                    let claude_color = match claude {
                        ClaudeStatus::Working => COLOR_WORKING,
                        ClaudeStatus::Done => COLOR_DONE,
                        ClaudeStatus::Waiting => COLOR_WAITING,
                        ClaudeStatus::Unknown => color,
                    };

                    let sel_mod = if selected { Modifier::REVERSED } else { Modifier::empty() };
                    let base_text = format!("   {icon} {}", session.name);
                    let mut spans = vec![Span::styled(
                        base_text,
                        Style::default().fg(color).add_modifier(sel_mod),
                    )];
                    if !claude_icon.is_empty() {
                        spans.push(Span::styled(
                            format!(" {claude_icon}"),
                            Style::default().fg(claude_color).add_modifier(sel_mod),
                        ));
                    }
                    Line::from(spans)
                }
            }
        })
        .collect();

    // Calculate scroll offset to keep selected item visible
    let visible_height = inner.height as usize;
    let scroll_offset = if app.selected >= visible_height {
        app.selected - visible_height + 1
    } else {
        0
    };

    let items = items.into_iter().skip(scroll_offset).collect::<Vec<_>>();
    let list = Paragraph::new(items);
    f.render_widget(list, inner);
}

fn draw_preview<T: TmuxClient>(f: &mut Frame, app: &App<T>, area: Rect) {
    let block = Block::default()
        .borders(Borders::TOP)
        .title(" Preview ")
        .style(Style::default());

    let inner_height = block.inner(area).height as usize;

    let content = if app.preview.is_empty() {
        "(no preview)".to_string()
    } else {
        // Show the bottom N lines to display the latest output
        let lines: Vec<&str> = app.preview.lines().collect();
        if lines.len() > inner_height {
            lines[lines.len() - inner_height..].join("\n")
        } else {
            app.preview.clone()
        }
    };

    let preview = Paragraph::new(content)
        .style(Style::default().fg(COLOR_PREVIEW))
        .block(block);

    f.render_widget(preview, area);
}

fn draw_footer<T: TmuxClient>(f: &mut Frame, app: &App<T>, area: Rect) {
    let keys = if app.search.active {
        if app.focused_category.is_some() {
            " ↑↓:Move  Enter:Switch  Esc:Exit search "
        } else {
            " ↑↓:Move  Enter:Switch  Esc:Cancel "
        }
    } else {
        match &app.mode {
            Mode::ConfirmKill(_) => " y:Confirm  n/Esc:Cancel ",
            Mode::CreateSession | Mode::RenameSession(_) => " Enter:Confirm  Esc:Cancel ",
            Mode::Help => " Esc/?:Close ",
            Mode::Normal if app.focused_category.is_some() => {
                " ↑↓:Move  Enter:Switch  /:Search  Esc:Back  ?:Help  C-x:Quit "
            }
            Mode::Normal => {
                " ↑↓:Move  ←→:Fold(x2=All)  Enter:Focus/Switch  /:Search  ?:Help  C-x:Quit "
            }
        }
    };

    // Render status message if present, otherwise keybindings
    let text = if let Some(ref msg) = app.status_message {
        format!(" {msg}")
    } else {
        keys.to_string()
    };

    let footer = Paragraph::new(text).style(
        Style::default()
            .fg(Color::Black)
            .bg(COLOR_HEADER)
            .add_modifier(Modifier::BOLD),
    );
    f.render_widget(footer, area);
}

fn draw_help_popup(f: &mut Frame) {
    let area = centered_rect(60, 70, f.area());
    f.render_widget(Clear, area);

    let help_text = vec![
        Line::from(Span::styled(
            " muxdash - Keybindings",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(" ↑/↓       Move selection"),
        Line::from(" Enter     Switch to session / Toggle category"),
        Line::from(" /         Search sessions"),
        Line::from(" Esc       Cancel search / Close popup"),
        Line::from(" Tab       Collapse/expand category"),
        Line::from(" c         Create new session"),
        Line::from(" x         Kill selected session"),
        Line::from(" R         Rename selected session"),
        Line::from(" r         Force refresh"),
        Line::from(" ?         Toggle this help"),
        Line::from(" Ctrl+x    Quit (tmux sessions preserved)"),
    ];

    let popup = Paragraph::new(help_text)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Help ")
                .style(Style::default().fg(COLOR_HEADER)),
        )
        .style(Style::default().fg(Color::White));
    f.render_widget(popup, area);
}

fn draw_confirm_popup(f: &mut Frame, names: &[String]) {
    let area = centered_rect(50, 30, f.area());
    f.render_widget(Clear, area);

    let mut text = vec![Line::from("")];
    if names.len() == 1 {
        text.push(Line::from(Span::styled(
            format!(" Kill session \"{}\"?", names[0]),
            Style::default()
                .fg(COLOR_DANGER)
                .add_modifier(Modifier::BOLD),
        )));
    } else {
        text.push(Line::from(Span::styled(
            format!(" Kill {} sessions?", names.len()),
            Style::default()
                .fg(COLOR_DANGER)
                .add_modifier(Modifier::BOLD),
        )));
        for name in names {
            text.push(Line::from(Span::styled(
                format!("   - {name}"),
                Style::default().fg(COLOR_DANGER),
            )));
        }
    }
    text.push(Line::from(""));
    text.push(Line::from(" Press y to confirm, n or Esc to cancel"));

    let popup = Paragraph::new(text).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Confirm ")
            .style(Style::default().fg(COLOR_DANGER)),
    );
    f.render_widget(popup, area);
}

fn draw_input_popup(f: &mut Frame, title: &str, input: &str) {
    let area = centered_rect(60, 20, f.area());
    f.render_widget(Clear, area);

    let text = vec![
        Line::from(""),
        Line::from(format!(" > {input}▏")),
    ];

    let popup = Paragraph::new(text).block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!(" {title} "))
            .style(Style::default().fg(COLOR_SEARCH)),
    );
    f.render_widget(popup, area);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}
