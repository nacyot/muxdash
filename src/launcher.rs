use std::env;
use std::fs;
use std::process::Command;

pub fn generate_layout(ratio: [u16; 2], muxdash_bin: &str, extra_args: &[String]) -> String {
    let left = ratio[0];
    let right = ratio[1];

    let args_str = if extra_args.is_empty() {
        "\"--inside\"".to_string()
    } else {
        let mut parts: Vec<String> = vec!["\"--inside\"".to_string()];
        for arg in extra_args {
            parts.push(format!("\"{}\"", arg.replace('"', "\\\"")));
        }
        parts.join(" ")
    };

    format!(
        r#"// muxdash auto-generated layout
layout {{
    pane split_direction="vertical" {{
        pane size="{left}%" {{
            command "{muxdash_bin}"
            args {args_str}
        }}
        pane size="{right}%" {{
            command "tmux"
            args "new-session" "-A" "-s" "default"
        }}
    }}
}}
"#
    )
}

pub fn is_inside_zellij() -> bool {
    env::var("ZELLIJ").is_ok()
}

pub fn launch_zellij(ratio: [u16; 2], extra_args: &[String]) -> Result<(), String> {
    let current_exe =
        env::current_exe().map_err(|e| format!("Failed to get current exe path: {e}"))?;

    let layout_content = generate_layout(ratio, current_exe.to_str().unwrap_or("muxdash"), extra_args);

    let tmp_dir = env::temp_dir().join("muxdash");
    fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("Failed to create temp dir: {e}"))?;

    let layout_path = tmp_dir.join("layout.kdl");
    fs::write(&layout_path, &layout_content)
        .map_err(|e| format!("Failed to write layout: {e}"))?;

    // Ensure tmux server is running
    let _ = Command::new("tmux").args(["start-server"]).output();

    let status = Command::new("zellij")
        .args(["--layout", layout_path.to_str().unwrap_or("layout.kdl")])
        .status()
        .map_err(|e| format!("Failed to launch zellij: {e}"))?;

    if !status.success() {
        return Err("zellij exited with error".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_layout_default() {
        let layout = generate_layout([35, 65], "/usr/local/bin/muxdash", &[]);
        assert!(layout.contains("35%"));
        assert!(layout.contains("65%"));
        assert!(layout.contains("/usr/local/bin/muxdash"));
        assert!(layout.contains("\"--inside\""));
        assert!(layout.contains("\"default\""));
    }

    #[test]
    fn test_generate_layout_with_extra_args() {
        let args = vec!["--category".to_string(), "bookalpi".to_string()];
        let layout = generate_layout([35, 65], "muxdash", &args);
        assert!(layout.contains("\"--category\""));
        assert!(layout.contains("\"bookalpi\""));
    }

    #[test]
    fn test_generate_layout_default_session() {
        let layout = generate_layout([35, 65], "muxdash", &[]);
        assert!(layout.contains("\"default\""));
    }

    #[test]
    fn test_is_inside_zellij_false() {
        let _ = is_inside_zellij();
    }
}
