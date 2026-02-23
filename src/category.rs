use crate::tmux::Session;
use std::collections::BTreeMap;

pub const OTHER_CATEGORY: &str = "other";

pub fn extract_category(session_name: &str, separator: &str) -> String {
    if separator.is_empty() {
        return OTHER_CATEGORY.to_string();
    }

    match session_name.split_once(separator) {
        Some(("", _)) => OTHER_CATEGORY.to_string(), // leading separator
        Some((prefix, _)) => prefix.to_string(),
        None => OTHER_CATEGORY.to_string(), // no separator found
    }
}

#[derive(Debug, Clone)]
pub struct CategoryGroup {
    pub key: String,
    pub label: String,
    pub sessions: Vec<Session>,
    pub collapsed: bool,
}

pub fn group_sessions(
    sessions: &[Session],
    separator: &str,
    label_fn: impl Fn(&str) -> String,
) -> Vec<CategoryGroup> {
    let mut groups: BTreeMap<String, Vec<Session>> = BTreeMap::new();

    for session in sessions {
        let cat = extract_category(&session.name, separator);
        groups.entry(cat).or_default().push(session.clone());
    }

    groups
        .into_iter()
        .map(|(key, sessions)| {
            let label = label_fn(&key);
            CategoryGroup {
                key,
                label,
                sessions,
                collapsed: false,
            }
        })
        .collect()
}

pub fn filter_by_category(sessions: &[Session], category: &str, separator: &str) -> Vec<Session> {
    sessions
        .iter()
        .filter(|s| extract_category(&s.name, separator) == category)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_session(name: &str) -> Session {
        Session {
            id: format!("${}", name.len()),
            name: name.to_string(),
            attached: false,
            windows: 1,
        }
    }

    #[test]
    fn test_extract_standard() {
        assert_eq!(extract_category("bookalpi-hello-world", "-"), "bookalpi");
        assert_eq!(extract_category("homelab-server", "-"), "homelab");
        assert_eq!(extract_category("vibe-project", "-"), "vibe");
    }

    #[test]
    fn test_extract_triple_dash() {
        // "homelab---mozzi" splits on first "-" → "homelab"
        assert_eq!(extract_category("homelab---mozzi-research", "-"), "homelab");
    }

    #[test]
    fn test_extract_no_separator() {
        assert_eq!(extract_category("work", "-"), "other");
        assert_eq!(extract_category("scratch", "-"), "other");
    }

    #[test]
    fn test_extract_leading_separator() {
        assert_eq!(extract_category("-scratch", "-"), "other");
    }

    #[test]
    fn test_extract_underscore_separator() {
        assert_eq!(extract_category("proj_backend_api", "_"), "proj");
    }

    #[test]
    fn test_extract_slash_separator() {
        assert_eq!(extract_category("team/project/task", "/"), "team");
    }

    #[test]
    fn test_extract_empty_separator() {
        assert_eq!(extract_category("anything", ""), "other");
    }

    #[test]
    fn test_extract_multi_char_separator() {
        assert_eq!(extract_category("bookalpi--hello", "--"), "bookalpi");
    }

    #[test]
    fn test_group_sessions() {
        let sessions = vec![
            make_session("bookalpi-web"),
            make_session("bookalpi-api"),
            make_session("homelab-nas"),
            make_session("work"),
        ];

        let groups = group_sessions(&sessions, "-", |k| k.to_uppercase());
        assert_eq!(groups.len(), 3);

        let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
        assert!(keys.contains(&"bookalpi"));
        assert!(keys.contains(&"homelab"));
        assert!(keys.contains(&"other"));

        let bookalpi = groups.iter().find(|g| g.key == "bookalpi").unwrap();
        assert_eq!(bookalpi.sessions.len(), 2);
        assert_eq!(bookalpi.label, "BOOKALPI");
    }

    #[test]
    fn test_group_sessions_empty() {
        let groups = group_sessions(&[], "-", |k| k.to_string());
        assert!(groups.is_empty());
    }

    #[test]
    fn test_filter_by_category() {
        let sessions = vec![
            make_session("bookalpi-web"),
            make_session("bookalpi-api"),
            make_session("homelab-nas"),
            make_session("work"),
        ];

        let filtered = filter_by_category(&sessions, "bookalpi", "-");
        assert_eq!(filtered.len(), 2);
        assert!(filtered.iter().all(|s| s.name.starts_with("bookalpi-")));

        let other = filter_by_category(&sessions, "other", "-");
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].name, "work");
    }

    #[test]
    fn test_filter_by_category_no_match() {
        let sessions = vec![make_session("bookalpi-web")];
        let filtered = filter_by_category(&sessions, "nonexistent", "-");
        assert!(filtered.is_empty());
    }
}
