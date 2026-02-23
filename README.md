# muxdash

tmux session dashboard. Runs inside zellij with a split layout — muxdash on the left, tmux on the right.

```
┌─ zellij ─────────────────────────────────────┐
│  muxdash (35%)      │  tmux (65%)            │
│                     │                        │
│  ▾ Bookalpi (2)     │  [active session]      │
│    ● bookalpi-web * │                        │
│    ○ bookalpi-api + │                        │
│  ▾ Other (1)        │                        │
│    ○ scratch        │                        │
└─────────────────────┴────────────────────────┘
```

## Install

```bash
cargo build --release
cp target/release/muxdash ~/.local/bin/
```

Or use the release script:

```bash
./scripts/release.sh
```

## Usage

```bash
muxdash                            # auto-launch with zellij
muxdash --standalone               # fullscreen TUI (no zellij)
muxdash --category bookalpi        # filter by category
```

## Keybindings

| Key | Action |
|-----|--------|
| `↑`/`↓` | Move selection |
| `Enter` | Switch session / Focus category |
| `/` | Search |
| `Tab` | Collapse/expand category |
| `←`/`→` | Fold/unfold (double-press: all) |
| `c` | Create session |
| `x` | Kill session/category |
| `R` | Rename session |
| `r` | Refresh |
| `?` | Help |
| `Ctrl+x` | Quit |

## Claude Code Integration

Track Claude Code agent status per tmux session:

```bash
muxdash hook-install               # auto-configure ~/.claude/settings.json
```

Status indicators: `*` working, `?` waiting, `+` done.

## Config

`~/.config/muxdash/config.toml`:

```toml
separator = "-"
refresh_interval_ms = 2000

[categories.bookalpi]
label = "Bookalpi"
```

Generate default config:

```bash
muxdash init
```
