use crate::tmux::Session;

#[derive(Debug, Clone)]
pub struct SearchState {
    pub query: String,
    pub active: bool,
}

impl SearchState {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            active: false,
        }
    }

    pub fn enter(&mut self) {
        self.active = true;
        self.query.clear();
    }

    pub fn exit(&mut self) {
        self.active = false;
        self.query.clear();
    }

    pub fn push_char(&mut self, c: char) {
        self.query.push(c);
    }

    pub fn pop_char(&mut self) {
        self.query.pop();
    }
}

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub filtered: Vec<Session>,
    pub total: usize,
}

impl SearchResult {
    pub fn display_count(&self) -> String {
        format!("{}/{}", self.filtered.len(), self.total)
    }
}

pub fn filter_sessions(sessions: &[Session], query: &str) -> SearchResult {
    let total = sessions.len();
    if query.is_empty() {
        return SearchResult {
            filtered: sessions.to_vec(),
            total,
        };
    }

    let q = query.to_lowercase();
    let filtered = sessions
        .iter()
        .filter(|s| s.name.to_lowercase().contains(&q))
        .cloned()
        .collect();

    SearchResult { filtered, total }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_session(name: &str) -> Session {
        Session {
            id: "$1".to_string(),
            name: name.to_string(),
            attached: false,
            windows: 1,
        }
    }

    fn sample_sessions() -> Vec<Session> {
        vec![
            make_session("bookalpi-web"),
            make_session("bookalpi-api"),
            make_session("homelab-nas"),
            make_session("vibe-project"),
            make_session("work"),
        ]
    }

    #[test]
    fn test_empty_query_returns_all() {
        let sessions = sample_sessions();
        let result = filter_sessions(&sessions, "");
        assert_eq!(result.filtered.len(), 5);
        assert_eq!(result.total, 5);
        assert_eq!(result.display_count(), "5/5");
    }

    #[test]
    fn test_filter_by_prefix() {
        let sessions = sample_sessions();
        let result = filter_sessions(&sessions, "bookalpi");
        assert_eq!(result.filtered.len(), 2);
        assert_eq!(result.total, 5);
        assert_eq!(result.display_count(), "2/5");
    }

    #[test]
    fn test_filter_case_insensitive() {
        let sessions = sample_sessions();
        let result = filter_sessions(&sessions, "BOOKALPI");
        assert_eq!(result.filtered.len(), 2);
    }

    #[test]
    fn test_filter_partial_match() {
        let sessions = sample_sessions();
        let result = filter_sessions(&sessions, "api");
        assert_eq!(result.filtered.len(), 1);
        assert_eq!(result.filtered[0].name, "bookalpi-api");
    }

    #[test]
    fn test_filter_no_match() {
        let sessions = sample_sessions();
        let result = filter_sessions(&sessions, "zzz");
        assert!(result.filtered.is_empty());
        assert_eq!(result.total, 5);
        assert_eq!(result.display_count(), "0/5");
    }

    #[test]
    fn test_filter_single_char() {
        let sessions = sample_sessions();
        let result = filter_sessions(&sessions, "w");
        // "bookalpi-web", "work"
        assert_eq!(result.filtered.len(), 2);
    }

    #[test]
    fn test_search_state_lifecycle() {
        let mut state = SearchState::new();
        assert!(!state.active);
        assert!(state.query.is_empty());

        state.enter();
        assert!(state.active);

        state.push_char('a');
        state.push_char('b');
        assert_eq!(state.query, "ab");

        state.pop_char();
        assert_eq!(state.query, "a");

        state.exit();
        assert!(!state.active);
        assert!(state.query.is_empty());
    }

    #[test]
    fn test_search_state_pop_empty() {
        let mut state = SearchState::new();
        state.enter();
        state.pop_char(); // should not panic
        assert!(state.query.is_empty());
    }
}
