use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const STATUS_DIR: &str = "/tmp/muxdash";
const STALE_SECS: u64 = 600; // 10 minutes = consider stale

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaudeStatus {
    Working,  // Claude is processing
    Waiting,  // Waiting for user/permission
    Done,     // Finished last task
    Unknown,  // No status file or stale
}

impl ClaudeStatus {
    pub fn icon(&self) -> &str {
        match self {
            ClaudeStatus::Working => "*",
            ClaudeStatus::Waiting => "?",
            ClaudeStatus::Done => "+",
            ClaudeStatus::Unknown => "",
        }
    }

    pub fn from_event(event: &str) -> Self {
        match event {
            "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => ClaudeStatus::Working,
            "Stop" => ClaudeStatus::Done,
            "Notification" => ClaudeStatus::Waiting,
            _ => ClaudeStatus::Unknown,
        }
    }
}

fn status_dir() -> PathBuf {
    PathBuf::from(STATUS_DIR)
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Read Claude status for a single tmux session.
pub fn read_session_status(session_name: &str) -> ClaudeStatus {
    let path = status_dir().join(session_name).join("current");

    let content = match fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return ClaudeStatus::Unknown,
    };

    // Format: "event\ttimestamp"
    let mut parts = content.trim().split('\t');
    let event = match parts.next() {
        Some(e) => e,
        None => return ClaudeStatus::Unknown,
    };
    let timestamp: u64 = parts.next().and_then(|t| t.parse().ok()).unwrap_or(0);

    let status = ClaudeStatus::from_event(event);

    // Done never goes stale; other statuses expire after STALE_SECS
    if status != ClaudeStatus::Done
        && timestamp > 0
        && now_epoch().saturating_sub(timestamp) > STALE_SECS
    {
        return ClaudeStatus::Unknown;
    }

    status
}

/// Read Claude status for all sessions at once.
pub fn read_all_statuses() -> HashMap<String, ClaudeStatus> {
    let mut statuses = HashMap::new();
    let dir = status_dir();

    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    let status = read_session_status(name);
                    if status != ClaudeStatus::Unknown {
                        statuses.insert(name.to_string(), status);
                    }
                }
            }
        }
    }

    statuses
}

/// Run the hook inline (replaces shell script).
/// Writes event + timestamp to /tmp/muxdash/<session>/current atomically.
pub fn run_hook(event: &str) -> Result<(), String> {
    let session = if std::env::var("TMUX").is_ok() {
        let output = std::process::Command::new("tmux")
            .args(["display-message", "-p", "#{session_name}"])
            .output()
            .map_err(|e| format!("tmux: {e}"))?;
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    } else {
        std::env::var("CLAUDE_SESSION_ID").unwrap_or_else(|_| "nosession".to_string())
    };

    let dir = status_dir().join(&session);
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir: {e}"))?;

    let tmp = dir.join(".status.tmp");
    let target = dir.join("current");
    let ts = now_epoch();
    fs::write(&tmp, format!("{event}\t{ts}\n")).map_err(|e| format!("write: {e}"))?;
    fs::rename(&tmp, &target).map_err(|e| format!("rename: {e}"))?;
    Ok(())
}

/// Generate the Claude Code settings.json hooks config.
pub fn hook_settings_json(script_path: &str) -> String {
    format!(
        r#"{{
  "hooks": {{
    "UserPromptSubmit": [
      {{
        "hooks": [
          {{ "type": "command", "command": "{script_path} UserPromptSubmit" }}
        ]
      }}
    ],
    "PreToolUse": [
      {{
        "hooks": [
          {{ "type": "command", "command": "{script_path} PreToolUse" }}
        ]
      }}
    ],
    "Stop": [
      {{
        "hooks": [
          {{ "type": "command", "command": "{script_path} Stop" }}
        ]
      }}
    ],
    "Notification": [
      {{
        "hooks": [
          {{ "type": "command", "command": "{script_path} Notification" }}
        ]
      }}
    ]
  }}
}}"#
    )
}

/// Build the hooks object for muxdash as a serde_json::Value.
fn muxdash_hook_entry(script_path: &str, event: &str) -> serde_json::Value {
    // Quote the script path in case it contains spaces
    let command = if script_path.contains(' ') {
        format!("'{script_path}' {event}")
    } else {
        format!("{script_path} {event}")
    };
    serde_json::json!({
        "hooks": [
            { "type": "command", "command": command }
        ]
    })
}

/// Merge muxdash hooks into an existing settings.json file.
/// Creates the file if it doesn't exist. Preserves existing settings and hooks.
pub fn merge_hooks_into_settings(
    settings_path: &std::path::Path,
    hook_script_path: &str,
) -> Result<(), String> {
    // Read existing or start fresh
    let mut root: serde_json::Value = if settings_path.exists() {
        let content = fs::read_to_string(settings_path)
            .map_err(|e| format!("Failed to read {}: {e}", settings_path.display()))?;
        serde_json::from_str(&content)
            .map_err(|e| format!("Failed to parse {}: {e}", settings_path.display()))?
    } else {
        serde_json::json!({})
    };

    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| "settings.json root is not an object".to_string())?;

    // Ensure "hooks" key exists as an object
    if !root_obj.contains_key("hooks") {
        root_obj.insert("hooks".to_string(), serde_json::json!({}));
    }
    let hooks_obj = root_obj
        .get_mut("hooks")
        .and_then(|v| v.as_object_mut())
        .ok_or_else(|| "\"hooks\" is not an object in settings.json".to_string())?;

    let events = ["UserPromptSubmit", "PreToolUse", "Stop", "Notification"];

    for event in &events {
        let entry = muxdash_hook_entry(hook_script_path, event);

        if let Some(arr) = hooks_obj.get_mut(*event).and_then(|v| v.as_array_mut()) {
            // Remove any old muxdash hook entries (e.g. with different path)
            arr.retain(|item| {
                let s = item.to_string();
                !s.contains("muxdash/hook.sh") && !s.contains("muxdash hook")
            });
            arr.push(entry);
        } else {
            // Create new array for this event
            hooks_obj.insert(event.to_string(), serde_json::json!([entry]));
        }
    }

    // Write back with pretty formatting
    if let Some(parent) = settings_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory: {e}"))?;
    }
    let output = serde_json::to_string_pretty(&root)
        .map_err(|e| format!("Failed to serialize: {e}"))?;
    fs::write(settings_path, output)
        .map_err(|e| format!("Failed to write {}: {e}", settings_path.display()))?;

    Ok(())
}

/// Auto-detect the default settings.json path (~/.claude/settings.json).
pub fn default_settings_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".claude").join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_claude_status_from_event() {
        assert_eq!(ClaudeStatus::from_event("UserPromptSubmit"), ClaudeStatus::Working);
        assert_eq!(ClaudeStatus::from_event("PreToolUse"), ClaudeStatus::Working);
        assert_eq!(ClaudeStatus::from_event("PostToolUse"), ClaudeStatus::Working);
        assert_eq!(ClaudeStatus::from_event("Stop"), ClaudeStatus::Done);
        assert_eq!(ClaudeStatus::from_event("Notification"), ClaudeStatus::Waiting);
        assert_eq!(ClaudeStatus::from_event("garbage"), ClaudeStatus::Unknown);
    }

    #[test]
    fn test_claude_status_icon() {
        assert_eq!(ClaudeStatus::Working.icon(), "*");
        assert_eq!(ClaudeStatus::Done.icon(), "+");
        assert_eq!(ClaudeStatus::Waiting.icon(), "?");
        assert_eq!(ClaudeStatus::Unknown.icon(), "");
    }

    #[test]
    fn test_read_session_status_missing() {
        assert_eq!(
            read_session_status("nonexistent-session-xyz"),
            ClaudeStatus::Unknown
        );
    }

    #[test]
    fn test_read_session_status_valid() {
        let dir = PathBuf::from(STATUS_DIR).join("muxdash-test-session");
        let _ = fs::create_dir_all(&dir);

        let ts = now_epoch();
        fs::write(dir.join("current"), format!("Stop\t{ts}")).unwrap();

        assert_eq!(read_session_status("muxdash-test-session"), ClaudeStatus::Done);

        // Cleanup
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_read_session_status_stale_working() {
        let dir = PathBuf::from(STATUS_DIR).join("muxdash-test-stale-w");
        let _ = fs::create_dir_all(&dir);

        let old_ts = now_epoch() - STALE_SECS - 100;
        fs::write(dir.join("current"), format!("PreToolUse\t{old_ts}")).unwrap();

        assert_eq!(read_session_status("muxdash-test-stale-w"), ClaudeStatus::Unknown);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_read_session_status_done_never_stale() {
        let dir = PathBuf::from(STATUS_DIR).join("muxdash-test-done-persist");
        let _ = fs::create_dir_all(&dir);

        let old_ts = now_epoch() - STALE_SECS - 1000;
        fs::write(dir.join("current"), format!("Stop\t{old_ts}")).unwrap();

        assert_eq!(read_session_status("muxdash-test-done-persist"), ClaudeStatus::Done);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_run_hook_writes_status() {
        let dir = PathBuf::from(STATUS_DIR).join("muxdash-test-hook");
        let _ = fs::remove_dir_all(&dir);
        // run_hook reads TMUX env; in test there's no tmux, so it falls back to CLAUDE_SESSION_ID
        std::env::set_var("CLAUDE_SESSION_ID", "muxdash-test-hook");
        std::env::remove_var("TMUX");
        run_hook("Stop").unwrap();
        let content = fs::read_to_string(dir.join("current")).unwrap();
        assert!(content.starts_with("Stop\t"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hook_settings_json() {
        let json = hook_settings_json("muxdash hook");
        assert!(json.contains("UserPromptSubmit"));
        assert!(json.contains("Stop"));
        assert!(json.contains("muxdash hook"));
    }

    #[test]
    fn test_merge_hooks_fresh_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        merge_hooks_into_settings(&path, "/usr/local/bin/hook.sh").unwrap();

        let content = fs::read_to_string(&path).unwrap();
        let val: serde_json::Value = serde_json::from_str(&content).unwrap();

        let hooks = &val["hooks"];
        assert!(hooks["UserPromptSubmit"].is_array());
        assert!(hooks["PreToolUse"].is_array());
        assert!(hooks["Stop"].is_array());
        assert!(hooks["Notification"].is_array());
        assert!(content.contains("hook.sh UserPromptSubmit"));
    }

    #[test]
    fn test_merge_hooks_existing_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        // Write existing settings with some other config
        fs::write(&path, r#"{"permissions": {"allow": ["Bash"]}, "hooks": {}}"#).unwrap();

        merge_hooks_into_settings(&path, "/home/user/.config/muxdash/hook.sh").unwrap();

        let content = fs::read_to_string(&path).unwrap();
        let val: serde_json::Value = serde_json::from_str(&content).unwrap();

        // Existing settings preserved
        assert!(val["permissions"]["allow"].is_array());
        // Hooks added
        assert!(val["hooks"]["Stop"].is_array());
    }

    #[test]
    fn test_merge_hooks_existing_hooks_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        // Write settings with existing hook on Stop event
        fs::write(&path, r#"{
            "hooks": {
                "Stop": [
                    {"hooks": [{"type": "command", "command": "notify-send done"}]}
                ]
            }
        }"#).unwrap();

        merge_hooks_into_settings(&path, "/home/user/.config/muxdash/hook.sh").unwrap();

        let content = fs::read_to_string(&path).unwrap();
        let val: serde_json::Value = serde_json::from_str(&content).unwrap();

        let stop = val["hooks"]["Stop"].as_array().unwrap();
        // Original hook + muxdash hook
        assert_eq!(stop.len(), 2);
        assert!(content.contains("notify-send done"));
        assert!(content.contains("muxdash/hook.sh Stop"));
    }

    #[test]
    fn test_merge_hooks_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        merge_hooks_into_settings(&path, "/home/user/.config/muxdash/hook.sh").unwrap();
        merge_hooks_into_settings(&path, "/home/user/.config/muxdash/hook.sh").unwrap();

        let content = fs::read_to_string(&path).unwrap();
        let val: serde_json::Value = serde_json::from_str(&content).unwrap();

        // Should not duplicate - still 1 entry per event
        let stop = val["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 1);
    }

    #[test]
    fn test_default_settings_path() {
        let path = default_settings_path();
        assert!(path.is_some());
        let p = path.unwrap();
        assert!(p.ends_with(".claude/settings.json"));
    }
}
