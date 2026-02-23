use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub attached: bool,
    pub windows: u32,
}

pub trait TmuxClient {
    fn list_sessions(&self) -> Result<Vec<Session>, String>;
    fn switch_client(&self, target: &str) -> Result<(), String>;
    fn capture_pane(&self, target: &str, lines: usize) -> Result<String, String>;
    fn new_session(&self, name: &str) -> Result<(), String>;
    fn kill_session(&self, name: &str) -> Result<(), String>;
    fn rename_session(&self, old: &str, new: &str) -> Result<(), String>;
}

fn validate_session_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Session name cannot be empty".to_string());
    }
    if name.contains('\n') || name.contains('\r') {
        return Err("Session name cannot contain newlines".to_string());
    }
    Ok(())
}

pub fn parse_session_line(line: &str) -> Option<Session> {
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() < 4 {
        return None;
    }
    Some(Session {
        id: parts[0].to_string(),
        name: parts[1].to_string(),
        attached: parts[2] != "0",
        windows: parts[3].parse().unwrap_or(0),
    })
}

pub struct RealTmuxClient;

impl RealTmuxClient {
    pub fn new() -> Self {
        Self
    }

    fn run_tmux(&self, args: &[&str]) -> Result<String, String> {
        let output = Command::new("tmux")
            .args(args)
            .output()
            .map_err(|e| format!("Failed to run tmux: {e}"))?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.contains("no server running") || stderr.contains("no sessions") {
                Ok(String::new())
            } else {
                Err(format!("tmux error: {stderr}"))
            }
        }
    }
}

impl TmuxClient for RealTmuxClient {
    fn list_sessions(&self) -> Result<Vec<Session>, String> {
        let output = self.run_tmux(&[
            "list-sessions",
            "-F",
            "#{session_id}\t#{session_name}\t#{session_attached}\t#{session_windows}",
        ])?;

        if output.is_empty() {
            return Ok(Vec::new());
        }

        Ok(output.lines().filter_map(parse_session_line).collect())
    }

    fn switch_client(&self, target: &str) -> Result<(), String> {
        validate_session_name(target)?;
        self.run_tmux(&["switch-client", "-t", target])?;
        Ok(())
    }

    fn capture_pane(&self, target: &str, lines: usize) -> Result<String, String> {
        validate_session_name(target)?;
        self.run_tmux(&[
            "capture-pane",
            "-pt",
            target,
            "-S",
            &format!("-{lines}"),
        ])
    }

    fn new_session(&self, name: &str) -> Result<(), String> {
        validate_session_name(name)?;
        self.run_tmux(&["new-session", "-d", "-s", name])?;
        Ok(())
    }

    fn kill_session(&self, name: &str) -> Result<(), String> {
        validate_session_name(name)?;
        self.run_tmux(&["kill-session", "-t", name])?;
        Ok(())
    }

    fn rename_session(&self, old: &str, new: &str) -> Result<(), String> {
        validate_session_name(old)?;
        validate_session_name(new)?;
        self.run_tmux(&["rename-session", "-t", old, new])?;
        Ok(())
    }
}

/// Test double for TmuxClient.
#[doc(hidden)]
#[allow(dead_code)]
pub struct FakeTmuxClient {
    pub sessions: Vec<Session>,
    pub capture_output: String,
    pub calls: std::cell::RefCell<Vec<String>>,
}

#[doc(hidden)]
#[allow(dead_code)]
impl FakeTmuxClient {
    pub fn new(sessions: Vec<Session>) -> Self {
        Self {
            sessions,
            capture_output: String::new(),
            calls: std::cell::RefCell::new(Vec::new()),
        }
    }

    pub fn with_capture(mut self, output: &str) -> Self {
        self.capture_output = output.to_string();
        self
    }

    pub fn get_calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

#[doc(hidden)]
impl TmuxClient for FakeTmuxClient {
    fn list_sessions(&self) -> Result<Vec<Session>, String> {
        self.calls.borrow_mut().push("list_sessions".to_string());
        Ok(self.sessions.clone())
    }

    fn switch_client(&self, target: &str) -> Result<(), String> {
        validate_session_name(target)?;
        self.calls
            .borrow_mut()
            .push(format!("switch_client:{target}"));
        Ok(())
    }

    fn capture_pane(&self, target: &str, lines: usize) -> Result<String, String> {
        validate_session_name(target)?;
        self.calls
            .borrow_mut()
            .push(format!("capture_pane:{target}:{lines}"));
        Ok(self.capture_output.clone())
    }

    fn new_session(&self, name: &str) -> Result<(), String> {
        validate_session_name(name)?;
        self.calls
            .borrow_mut()
            .push(format!("new_session:{name}"));
        Ok(())
    }

    fn kill_session(&self, name: &str) -> Result<(), String> {
        validate_session_name(name)?;
        self.calls
            .borrow_mut()
            .push(format!("kill_session:{name}"));
        Ok(())
    }

    fn rename_session(&self, old: &str, new: &str) -> Result<(), String> {
        validate_session_name(old)?;
        validate_session_name(new)?;
        self.calls
            .borrow_mut()
            .push(format!("rename_session:{old}:{new}"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_session_line_valid() {
        let line = "$1\tmy-session\t1\t3";
        let session = parse_session_line(line).unwrap();
        assert_eq!(session.id, "$1");
        assert_eq!(session.name, "my-session");
        assert!(session.attached);
        assert_eq!(session.windows, 3);
    }

    #[test]
    fn test_parse_session_line_detached() {
        let line = "$2\twork\t0\t1";
        let session = parse_session_line(line).unwrap();
        assert!(!session.attached);
    }

    #[test]
    fn test_parse_session_line_too_few_fields() {
        assert!(parse_session_line("$1\twork").is_none());
    }

    #[test]
    fn test_parse_session_line_invalid_windows() {
        let line = "$1\twork\t0\tabc";
        let session = parse_session_line(line).unwrap();
        assert_eq!(session.windows, 0); // fallback
    }

    #[test]
    fn test_validate_session_name_ok() {
        assert!(validate_session_name("my-session").is_ok());
        assert!(validate_session_name("with spaces").is_ok());
        assert!(validate_session_name("with/slash").is_ok());
        assert!(validate_session_name("with_under").is_ok());
    }

    #[test]
    fn test_validate_session_name_empty() {
        assert!(validate_session_name("").is_err());
    }

    #[test]
    fn test_validate_session_name_newline() {
        assert!(validate_session_name("bad\nname").is_err());
        assert!(validate_session_name("bad\rname").is_err());
    }

    #[test]
    fn test_fake_client_list_sessions() {
        let fake = FakeTmuxClient::new(vec![Session {
            id: "$1".to_string(),
            name: "test".to_string(),
            attached: false,
            windows: 1,
        }]);
        let sessions = fake.list_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].name, "test");
    }

    #[test]
    fn test_fake_client_records_calls() {
        let fake = FakeTmuxClient::new(vec![]);
        fake.switch_client("dev").unwrap();
        fake.capture_pane("dev", 100).unwrap();
        fake.new_session("new").unwrap();
        fake.kill_session("old").unwrap();
        fake.rename_session("old", "new").unwrap();

        let calls = fake.get_calls();
        assert_eq!(calls[0], "switch_client:dev");
        assert_eq!(calls[1], "capture_pane:dev:100");
        assert_eq!(calls[2], "new_session:new");
        assert_eq!(calls[3], "kill_session:old");
        assert_eq!(calls[4], "rename_session:old:new");
    }

    #[test]
    fn test_fake_client_rejects_newline() {
        let fake = FakeTmuxClient::new(vec![]);
        assert!(fake.switch_client("bad\nname").is_err());
        assert!(fake.new_session("bad\rname").is_err());
    }
}
