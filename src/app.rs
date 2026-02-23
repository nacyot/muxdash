use crate::category::{self, CategoryGroup};
use crate::config::Config;
use crate::search::{self, SearchState};
use crate::status::{self, ClaudeStatus};
use crate::tmux::{Session, TmuxClient};
use std::collections::HashMap;
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    Normal,
    Help,
    ConfirmKill(Vec<String>), // session names to kill
    CreateSession,
    RenameSession(String), // old session name
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    None,
    Quit,
    FocusTmux,
}

pub struct App<T: TmuxClient> {
    pub tmux: T,
    pub config: Config,
    pub mode: Mode,
    pub all_sessions: Vec<Session>,
    pub groups: Vec<CategoryGroup>,
    pub visible_items: Vec<VisibleItem>,
    pub selected: usize,
    pub preview: String,
    pub search: SearchState,
    pub input_buffer: String,
    pub status_message: Option<String>,
    pub category_filter: Option<String>,
    pub focused_category: Option<String>,
    pub claude_statuses: HashMap<String, ClaudeStatus>,
    last_refresh: Option<Instant>,
    last_arrow: Option<(ArrowDir, Instant)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArrowDir {
    Left,
    Right,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum VisibleItem {
    CategoryHeader {
        index: usize,
        key: String,
        label: String,
        count: usize,
        collapsed: bool,
    },
    SessionEntry {
        session: Session,
    },
}

impl<T: TmuxClient> App<T> {
    pub fn new(tmux: T, config: Config, category_filter: Option<String>) -> Self {
        let mut app = Self {
            tmux,
            config,
            mode: Mode::Normal,
            all_sessions: Vec::new(),
            groups: Vec::new(),
            visible_items: Vec::new(),
            selected: 0,
            preview: String::new(),
            search: SearchState::new(),
            input_buffer: String::new(),
            status_message: None,
            category_filter,
            focused_category: None,
            claude_statuses: HashMap::new(),
            last_refresh: None,
            last_arrow: None,
        };
        app.refresh_sessions();
        app
    }

    pub fn should_refresh(&self) -> bool {
        match self.last_refresh {
            None => true,
            Some(t) => t.elapsed().as_millis() >= self.config.refresh_interval_ms as u128,
        }
    }

    pub fn refresh_sessions(&mut self) {
        match self.tmux.list_sessions() {
            Ok(sessions) => {
                self.all_sessions = if let Some(ref cat) = self.category_filter {
                    category::filter_by_category(&sessions, cat, &self.config.separator)
                } else {
                    sessions
                };
            }
            Err(e) => {
                self.status_message = Some(format!("tmux error: {e}"));
            }
        }
        self.claude_statuses = status::read_all_statuses();
        self.rebuild_visible();
        self.last_refresh = Some(Instant::now());
    }

    fn rebuild_visible(&mut self) {
        // Apply category focus first, then search within that
        let base_sessions = if let Some(ref cat) = self.focused_category {
            category::filter_by_category(&self.all_sessions, cat, &self.config.separator)
        } else {
            self.all_sessions.clone()
        };

        let sessions = if self.search.active {
            let result = search::filter_sessions(&base_sessions, &self.search.query);
            result.filtered
        } else {
            base_sessions
        };

        // Preserve collapsed state from previous groups
        let old_collapsed: std::collections::HashMap<String, bool> = self
            .groups
            .iter()
            .map(|g| (g.key.clone(), g.collapsed))
            .collect();

        self.groups =
            category::group_sessions(&sessions, &self.config.separator, |k| {
                self.config.category_label(k)
            });

        // Restore collapsed state
        for group in &mut self.groups {
            if let Some(&collapsed) = old_collapsed.get(&group.key) {
                group.collapsed = collapsed;
            }
        }

        let mut items = Vec::new();
        for (i, group) in self.groups.iter().enumerate() {
            items.push(VisibleItem::CategoryHeader {
                index: i,
                key: group.key.clone(),
                label: group.label.clone(),
                count: group.sessions.len(),
                collapsed: group.collapsed,
            });
            if !group.collapsed {
                for session in &group.sessions {
                    items.push(VisibleItem::SessionEntry {
                        session: session.clone(),
                    });
                }
            }
        }
        self.visible_items = items;

        if self.selected >= self.visible_items.len() {
            self.selected = self.visible_items.len().saturating_sub(1);
        }

        self.update_preview();
    }

    fn update_preview(&mut self) {
        if let Some(session) = self.selected_session() {
            match self.tmux.capture_pane(&session.name, 100) {
                Ok(content) => self.preview = content,
                Err(_) => self.preview = "(preview unavailable)".to_string(),
            }
        } else {
            self.preview.clear();
        }
    }

    pub fn selected_session(&self) -> Option<Session> {
        match self.visible_items.get(self.selected) {
            Some(VisibleItem::SessionEntry { session }) => Some(session.clone()),
            _ => None,
        }
    }

    pub fn session_claude_status(&self, session_name: &str) -> &ClaudeStatus {
        self.claude_statuses
            .get(session_name)
            .unwrap_or(&ClaudeStatus::Unknown)
    }

    pub fn search_display_count(&self) -> String {
        let base = if let Some(ref cat) = self.focused_category {
            category::filter_by_category(&self.all_sessions, cat, &self.config.separator)
        } else {
            self.all_sessions.clone()
        };
        let result = search::filter_sessions(&base, &self.search.query);
        result.display_count()
    }

    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
            self.update_preview();
        }
    }

    pub fn move_down(&mut self) {
        if self.selected + 1 < self.visible_items.len() {
            self.selected += 1;
            self.update_preview();
        }
    }

    /// Find the group index for the currently selected item.
    /// Works for both category headers and session entries.
    /// Returns (group_index, visible_position_of_parent_header).
    fn selected_group_info(&self) -> Option<(usize, usize)> {
        match self.visible_items.get(self.selected) {
            Some(VisibleItem::CategoryHeader { index, .. }) => Some((*index, self.selected)),
            Some(VisibleItem::SessionEntry { .. }) => {
                // Walk backwards to find the parent category header
                for i in (0..self.selected).rev() {
                    if let VisibleItem::CategoryHeader { index, .. } = &self.visible_items[i] {
                        return Some((*index, i));
                    }
                }
                None
            }
            None => None,
        }
    }

    fn set_collapsed(&mut self, group_idx: usize, collapsed: bool, move_to_header: usize) {
        if let Some(group) = self.groups.get_mut(group_idx) {
            if collapsed {
                self.selected = move_to_header;
            }
            group.collapsed = collapsed;
        }
        self.rebuild_visible();
    }

    pub fn toggle_collapse(&mut self) {
        if let Some((idx, header_pos)) = self.selected_group_info() {
            let will_collapse = !self.groups.get(idx).map_or(false, |g| g.collapsed);
            self.set_collapsed(idx, will_collapse, header_pos);
        }
    }

    pub fn collapse_selected(&mut self) {
        if let Some((idx, header_pos)) = self.selected_group_info() {
            self.set_collapsed(idx, true, header_pos);
        }
    }

    pub fn expand_selected(&mut self) {
        if let Some((idx, header_pos)) = self.selected_group_info() {
            self.set_collapsed(idx, false, header_pos);
        }
    }

    pub fn collapse_all(&mut self) {
        // Find which group the cursor is in, so we land on its header
        let target_group = self.selected_group_info().map(|(idx, _)| idx);
        for group in &mut self.groups {
            group.collapsed = true;
        }
        self.rebuild_visible();
        // After collapse_all, visible items are only headers.
        // Move cursor to the header of the group we were in.
        if let Some(target) = target_group {
            for (i, item) in self.visible_items.iter().enumerate() {
                if let VisibleItem::CategoryHeader { index, .. } = item {
                    if *index == target {
                        self.selected = i;
                        break;
                    }
                }
            }
        }
    }

    pub fn expand_all(&mut self) {
        for group in &mut self.groups {
            group.collapsed = false;
        }
        self.rebuild_visible();
    }

    /// Handle arrow key with double-press detection.
    /// Returns true if this was a double-press (collapse/expand all).
    pub fn handle_arrow(&mut self, dir: ArrowDir) -> bool {
        const DOUBLE_PRESS_MS: u128 = 400;
        let now = Instant::now();

        if let Some((last_dir, last_time)) = self.last_arrow {
            if last_dir == dir && now.duration_since(last_time).as_millis() < DOUBLE_PRESS_MS {
                self.last_arrow = None;
                match dir {
                    ArrowDir::Left => self.collapse_all(),
                    ArrowDir::Right => self.expand_all(),
                }
                return true;
            }
        }

        self.last_arrow = Some((dir, now));
        match dir {
            ArrowDir::Left => self.collapse_selected(),
            ArrowDir::Right => self.expand_selected(),
        }
        false
    }

    pub fn handle_enter(&mut self) -> Action {
        if let Some(session) = self.selected_session() {
            if let Err(e) = self.tmux.switch_client(&session.name) {
                self.status_message = Some(format!("Switch failed: {e}"));
                return Action::None;
            }
            return Action::FocusTmux;
        }
        // If on a category header, focus that category
        if let Some((_, _)) = self.selected_group_info() {
            if let Some(VisibleItem::CategoryHeader { key, .. }) =
                self.visible_items.get(self.selected)
            {
                self.focus_category(key.clone());
            }
        }
        Action::None
    }

    pub fn focus_category(&mut self, category: String) {
        self.focused_category = Some(category);
        self.selected = 0;
        self.rebuild_visible();
    }

    pub fn unfocus_category(&mut self) {
        self.focused_category = None;
        self.selected = 0;
        self.rebuild_visible();
    }

    /// Handle ESC with stack-based priority:
    /// search active → exit search
    /// category focused → unfocus category
    pub fn handle_esc(&mut self) -> bool {
        if self.search.active {
            self.exit_search();
            return true;
        }
        if self.focused_category.is_some() {
            self.unfocus_category();
            return true;
        }
        false
    }

    pub fn enter_search(&mut self) {
        self.search.enter();
        self.rebuild_visible();
    }

    pub fn exit_search(&mut self) {
        self.search.exit();
        self.rebuild_visible();
    }

    pub fn search_input(&mut self, c: char) {
        self.search.push_char(c);
        self.rebuild_visible();
    }

    pub fn search_backspace(&mut self) {
        self.search.pop_char();
        self.rebuild_visible();
    }

    pub fn enter_create_session(&mut self) {
        self.mode = Mode::CreateSession;
        self.input_buffer.clear();
    }

    pub fn confirm_create_session(&mut self) {
        let name = self.input_buffer.clone();
        if name.is_empty() {
            self.mode = Mode::Normal;
            return;
        }
        match self.tmux.new_session(&name) {
            Ok(()) => {
                self.status_message = Some(format!("Created session: {name}"));
                self.refresh_sessions();
            }
            Err(e) => {
                self.status_message = Some(format!("Create failed: {e}"));
            }
        }
        self.mode = Mode::Normal;
    }

    pub fn enter_kill_session(&mut self) {
        if let Some(session) = self.selected_session() {
            self.mode = Mode::ConfirmKill(vec![session.name]);
        } else if let Some(VisibleItem::CategoryHeader { index, .. }) =
            self.visible_items.get(self.selected)
        {
            if let Some(group) = self.groups.get(*index) {
                let names: Vec<String> = group.sessions.iter().map(|s| s.name.clone()).collect();
                if !names.is_empty() {
                    self.mode = Mode::ConfirmKill(names);
                }
            }
        }
    }

    pub fn confirm_kill_session(&mut self) {
        if let Mode::ConfirmKill(ref names) = self.mode {
            let names = names.clone();
            let mut killed = 0;
            let mut last_err = None;
            for name in &names {
                match self.tmux.kill_session(name) {
                    Ok(()) => killed += 1,
                    Err(e) => last_err = Some(e),
                }
            }
            if let Some(e) = last_err {
                self.status_message = Some(format!("Kill failed ({killed}/{} killed): {e}", names.len()));
            } else if killed == 1 {
                self.status_message = Some(format!("Killed session: {}", names[0]));
            } else {
                self.status_message = Some(format!("Killed {killed} sessions"));
            }
            self.refresh_sessions();
        }
        self.mode = Mode::Normal;
    }

    pub fn enter_rename_session(&mut self) {
        if let Some(session) = self.selected_session() {
            self.mode = Mode::RenameSession(session.name.clone());
            self.input_buffer = session.name;
        }
    }

    pub fn confirm_rename_session(&mut self) {
        if let Mode::RenameSession(ref old) = self.mode {
            let old = old.clone();
            let new_name = self.input_buffer.clone();
            if new_name.is_empty() || new_name == old {
                self.mode = Mode::Normal;
                return;
            }
            match self.tmux.rename_session(&old, &new_name) {
                Ok(()) => {
                    self.status_message = Some(format!("Renamed: {old} → {new_name}"));
                    self.refresh_sessions();
                }
                Err(e) => {
                    self.status_message = Some(format!("Rename failed: {e}"));
                }
            }
        }
        self.mode = Mode::Normal;
    }

    pub fn handle_quit(&mut self) -> Action {
        // Detach tmux client, then signal zellij to quit
        let _ = Command::new("tmux").args(["detach-client"]).output();
        let _ = Command::new("zellij").args(["action", "quit"]).output();
        Action::Quit
    }

    pub fn focus_tmux_pane(&self) {
        let _ = Command::new("zellij")
            .args(["action", "focus-next-pane"])
            .output();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tmux::FakeTmuxClient;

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

    fn make_app() -> App<FakeTmuxClient> {
        let fake = FakeTmuxClient::new(make_sessions()).with_capture("$ echo hello\nhello\n$");
        App::new(fake, Config::default(), None)
    }

    #[test]
    fn test_initial_state() {
        let app = make_app();
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.all_sessions.len(), 4);
        assert!(!app.visible_items.is_empty());
        assert_eq!(app.selected, 0);
    }

    #[test]
    fn test_category_grouping() {
        let app = make_app();
        // Should have 3 groups: bookalpi, homelab, other
        assert_eq!(app.groups.len(), 3);
        let keys: Vec<&str> = app.groups.iter().map(|g| g.key.as_str()).collect();
        assert!(keys.contains(&"bookalpi"));
        assert!(keys.contains(&"homelab"));
        assert!(keys.contains(&"other"));
    }

    #[test]
    fn test_visible_items_structure() {
        let app = make_app();
        // 3 category headers + 4 sessions = 7 items
        assert_eq!(app.visible_items.len(), 7);

        // First item should be a category header
        matches!(
            &app.visible_items[0],
            VisibleItem::CategoryHeader { key, .. } if key == "bookalpi"
        );
    }

    #[test]
    fn test_move_up_down() {
        let mut app = make_app();
        assert_eq!(app.selected, 0);

        app.move_down();
        assert_eq!(app.selected, 1);

        app.move_down();
        assert_eq!(app.selected, 2);

        app.move_up();
        assert_eq!(app.selected, 1);

        // Can't go past 0
        app.move_up();
        app.move_up();
        assert_eq!(app.selected, 0);
    }

    #[test]
    fn test_move_down_boundary() {
        let mut app = make_app();
        let max = app.visible_items.len() - 1;
        for _ in 0..100 {
            app.move_down();
        }
        assert_eq!(app.selected, max);
    }

    #[test]
    fn test_selected_session() {
        let mut app = make_app();
        // First item is category header
        assert!(app.selected_session().is_none());

        // Move to first session (original insertion order: web first)
        app.move_down();
        let session = app.selected_session().unwrap();
        assert_eq!(session.name, "bookalpi-web");
    }

    #[test]
    fn test_toggle_collapse() {
        let mut app = make_app();
        // Select first category header (bookalpi)
        assert_eq!(app.selected, 0);

        let initial_len = app.visible_items.len();
        app.toggle_collapse();

        // 2 sessions hidden, so 2 fewer items
        assert_eq!(app.visible_items.len(), initial_len - 2);
    }

    #[test]
    fn test_search_mode() {
        let mut app = make_app();
        app.enter_search();
        assert!(app.search.active);

        app.search_input('w');
        app.search_input('e');
        app.search_input('b');

        // Should filter to "bookalpi-web"
        let session_count = app
            .visible_items
            .iter()
            .filter(|i| matches!(i, VisibleItem::SessionEntry { .. }))
            .count();
        assert_eq!(session_count, 1);

        app.exit_search();
        assert!(!app.search.active);

        // All sessions visible again
        let session_count = app
            .visible_items
            .iter()
            .filter(|i| matches!(i, VisibleItem::SessionEntry { .. }))
            .count();
        assert_eq!(session_count, 4);
    }

    #[test]
    fn test_search_backspace() {
        let mut app = make_app();
        app.enter_search();
        app.search_input('x');
        app.search_input('y');
        app.search_input('z');

        let count = app
            .visible_items
            .iter()
            .filter(|i| matches!(i, VisibleItem::SessionEntry { .. }))
            .count();
        assert_eq!(count, 0);

        app.search_backspace();
        app.search_backspace();
        app.search_backspace();

        let count = app
            .visible_items
            .iter()
            .filter(|i| matches!(i, VisibleItem::SessionEntry { .. }))
            .count();
        assert_eq!(count, 4);
    }

    #[test]
    fn test_search_display_count() {
        let mut app = make_app();
        app.enter_search();
        app.search_input('b');
        // 'b' matches: bookalpi-web, bookalpi-api, homelab-nas (contains 'b')
        assert_eq!(app.search_display_count(), "3/4");
    }

    #[test]
    fn test_handle_enter_on_session() {
        let mut app = make_app();
        app.move_down(); // move to first session
        let action = app.handle_enter();
        assert_eq!(action, Action::FocusTmux);

        let calls = app.tmux.get_calls();
        assert!(calls.iter().any(|c| c.starts_with("switch_client:")));
    }

    #[test]
    fn test_handle_enter_on_category_toggles() {
        let mut app = make_app();
        // selected is on category header
        let initial = app.visible_items.len();
        let action = app.handle_enter();
        assert_eq!(action, Action::None);
        assert_ne!(app.visible_items.len(), initial); // collapsed
    }

    #[test]
    fn test_create_session() {
        let mut app = make_app();
        app.enter_create_session();
        assert_eq!(app.mode, Mode::CreateSession);

        app.input_buffer = "new-session".to_string();
        app.confirm_create_session();
        assert_eq!(app.mode, Mode::Normal);

        let calls = app.tmux.get_calls();
        assert!(calls.iter().any(|c| c == "new_session:new-session"));
    }

    #[test]
    fn test_create_session_empty_name() {
        let mut app = make_app();
        app.enter_create_session();
        app.confirm_create_session(); // empty name
        assert_eq!(app.mode, Mode::Normal);

        let calls = app.tmux.get_calls();
        assert!(!calls.iter().any(|c| c.starts_with("new_session:")));
    }

    #[test]
    fn test_kill_session() {
        let mut app = make_app();
        app.move_down(); // select session
        app.enter_kill_session();

        let names = if let Mode::ConfirmKill(ref names) = app.mode {
            names.clone()
        } else {
            panic!("Expected ConfirmKill mode");
        };
        assert_eq!(names.len(), 1);

        app.confirm_kill_session();
        assert_eq!(app.mode, Mode::Normal);

        let calls = app.tmux.get_calls();
        assert!(calls.iter().any(|c| c == &format!("kill_session:{}", names[0])));
    }

    #[test]
    fn test_kill_category() {
        let mut app = make_app();
        // selected=0 is a category header
        app.enter_kill_session();

        let names = if let Mode::ConfirmKill(ref names) = app.mode {
            names.clone()
        } else {
            panic!("Expected ConfirmKill mode");
        };
        assert!(names.len() > 1);

        app.confirm_kill_session();
        assert_eq!(app.mode, Mode::Normal);

        let calls = app.tmux.get_calls();
        for name in &names {
            assert!(calls.iter().any(|c| c == &format!("kill_session:{name}")));
        }
    }

    #[test]
    fn test_rename_session() {
        let mut app = make_app();
        app.move_down();
        app.enter_rename_session();
        assert!(matches!(app.mode, Mode::RenameSession(_)));

        app.input_buffer = "renamed".to_string();
        app.confirm_rename_session();
        assert_eq!(app.mode, Mode::Normal);

        let calls = app.tmux.get_calls();
        assert!(calls.iter().any(|c| c.starts_with("rename_session:")));
    }

    #[test]
    fn test_category_filter() {
        let fake = FakeTmuxClient::new(make_sessions());
        let app = App::new(fake, Config::default(), Some("bookalpi".to_string()));

        assert_eq!(app.all_sessions.len(), 2);
        assert!(app.all_sessions.iter().all(|s| s.name.starts_with("bookalpi")));
    }

    #[test]
    fn test_preview_updates_on_move() {
        let mut app = make_app();
        app.move_down();
        assert!(!app.preview.is_empty());
    }

    #[test]
    fn test_status_message() {
        let mut app = make_app();
        assert!(app.status_message.is_none());

        app.status_message = Some("Test message".to_string());
        assert_eq!(app.status_message.as_deref(), Some("Test message"));
    }

    #[test]
    fn test_collapse_selected_on_header() {
        let mut app = make_app();
        let initial = app.visible_items.len(); // 7 items
        app.collapse_selected(); // collapse bookalpi (2 sessions)
        assert_eq!(app.visible_items.len(), initial - 2);
    }

    #[test]
    fn test_expand_selected_on_header() {
        let mut app = make_app();
        app.collapse_selected();
        let collapsed_len = app.visible_items.len();
        app.expand_selected();
        assert_eq!(app.visible_items.len(), collapsed_len + 2);
    }

    #[test]
    fn test_collapse_selected_on_session_item() {
        let mut app = make_app();
        let initial = app.visible_items.len(); // 7
        app.move_down(); // on bookalpi-web (session under bookalpi)
        app.collapse_selected(); // should collapse parent bookalpi
        assert_eq!(app.visible_items.len(), initial - 2);
    }

    #[test]
    fn test_expand_selected_on_session_item() {
        let mut app = make_app();
        // Collapse homelab first
        // Find homelab header index
        for i in 0..app.visible_items.len() {
            if let VisibleItem::CategoryHeader { key, .. } = &app.visible_items[i] {
                if key == "homelab" {
                    app.selected = i;
                    break;
                }
            }
        }
        app.collapse_selected();
        let collapsed_len = app.visible_items.len();
        // Now move to a session under bookalpi and try expand_selected on bookalpi
        app.selected = 1; // first session under bookalpi
        app.expand_selected(); // bookalpi is already expanded, no change
        assert_eq!(app.visible_items.len(), collapsed_len);
    }

    #[test]
    fn test_collapse_all() {
        let mut app = make_app();
        app.collapse_all();
        // Only category headers remain (3 categories)
        assert_eq!(app.visible_items.len(), 3);
        assert!(app.visible_items.iter().all(|i| matches!(i, VisibleItem::CategoryHeader { .. })));
    }

    #[test]
    fn test_expand_all() {
        let mut app = make_app();
        app.collapse_all();
        assert_eq!(app.visible_items.len(), 3);
        app.expand_all();
        // 3 headers + 4 sessions = 7
        assert_eq!(app.visible_items.len(), 7);
    }

    #[test]
    fn test_toggle_collapse_on_session_item() {
        let mut app = make_app();
        let initial = app.visible_items.len();
        app.move_down(); // on a session
        app.toggle_collapse(); // should toggle parent category
        assert_eq!(app.visible_items.len(), initial - 2);
    }

    #[test]
    fn test_focus_category() {
        let mut app = make_app();
        app.focus_category("bookalpi".to_string());
        assert_eq!(app.focused_category.as_deref(), Some("bookalpi"));
        // Only bookalpi sessions visible (1 group header + 2 sessions)
        let session_count = app
            .visible_items
            .iter()
            .filter(|i| matches!(i, VisibleItem::SessionEntry { .. }))
            .count();
        assert_eq!(session_count, 2);
    }

    #[test]
    fn test_unfocus_category() {
        let mut app = make_app();
        app.focus_category("bookalpi".to_string());
        app.unfocus_category();
        assert!(app.focused_category.is_none());
        // All 4 sessions visible again
        let session_count = app
            .visible_items
            .iter()
            .filter(|i| matches!(i, VisibleItem::SessionEntry { .. }))
            .count();
        assert_eq!(session_count, 4);
    }

    #[test]
    fn test_search_within_focused_category() {
        let mut app = make_app();
        app.focus_category("bookalpi".to_string());
        app.enter_search();
        app.search_input('a');
        app.search_input('p');
        app.search_input('i');
        // "api" matches only within bookalpi
        let session_count = app
            .visible_items
            .iter()
            .filter(|i| matches!(i, VisibleItem::SessionEntry { .. }))
            .count();
        assert_eq!(session_count, 1);
        assert_eq!(app.search_display_count(), "1/2"); // 1 of 2 bookalpi sessions
    }

    #[test]
    fn test_handle_esc_stack_search_then_focus() {
        let mut app = make_app();
        app.focus_category("bookalpi".to_string());
        app.enter_search();
        app.search_input('w');

        // First ESC: exits search, stays focused
        assert!(app.handle_esc());
        assert!(!app.search.active);
        assert_eq!(app.focused_category.as_deref(), Some("bookalpi"));

        // Second ESC: exits category focus
        assert!(app.handle_esc());
        assert!(app.focused_category.is_none());
    }

    #[test]
    fn test_handle_esc_no_focus_no_search() {
        let mut app = make_app();
        assert!(!app.handle_esc()); // nothing to exit
    }

    #[test]
    fn test_enter_on_category_focuses() {
        let mut app = make_app();
        // selected is on first category header (bookalpi)
        let action = app.handle_enter();
        assert_eq!(action, Action::None);
        assert_eq!(app.focused_category.as_deref(), Some("bookalpi"));
    }
}
