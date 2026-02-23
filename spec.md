# muxdash spec

## 컨셉

tmux 세션 대시보드. zellij 안에서 왼쪽 패널로 동작하며, 오른쪽에 tmux 클라이언트가 붙는다.
세션을 탐색/검색/전환/생성/삭제/이름변경할 수 있고, Claude Code 작업 상태를 실시간 표시한다.

단일 Rust 바이너리가 런처 + TUI 패널 + hook 핸들러 역할을 모두 수행한다. 별도 스크립트 없음.

## 레이아웃

### zellij 모드 (기본)

```
┌─ zellij ──────────────────────────────────────────┐
│  muxdash (35%)         │  tmux (65%)              │
│                        │                          │
│  헤더: 타이틀 + 범례   │  [active tmux session]   │
│  ───────────────────── │                          │
│  ▾ Bookalpi (2)        │                          │
│    ● bookalpi-web *    │                          │
│    ○ bookalpi-api +    │                          │
│  ▾ Other (1)           │                          │
│    ○ work              │                          │
│  ───────────────────── │                          │
│  Preview (하단)        │                          │
│  $ echo hello          │                          │
│  ───────────────────── │                          │
│  키바인딩 footer       │                          │
└────────────────────────┴──────────────────────────┘
```

### standalone 모드 (`--standalone`)

zellij 없이 풀스크린 TUI. Enter시 `switch-client`로 세션 전환.

### 실행 흐름

1. `muxdash` 실행
2. `--inside` 또는 `--standalone` 플래그 → TUI 직접 실행
3. `$ZELLIJ` 환경변수 있음 → zellij 내부이므로 TUI 직접 실행
4. 둘 다 아님 → zellij 자동 실행
   - 임시 KDL layout 파일 생성 (`/tmp/muxdash/layout.kdl`)
   - 왼쪽 pane: `muxdash --inside` (자기 자신 재실행)
   - 오른쪽 pane: `tmux new-session -A -s "default"` (있으면 attach, 없으면 생성)
   - `tmux start-server` 선행 호출로 서버 보장
   - `zellij --layout <path>` 로 실행

## 세션 목록

- `tmux list-sessions -F "#{session_id}\t#{session_name}\t#{session_attached}\t#{session_windows}"` 로 조회
- 자동 갱신: 기본 2초 간격 (config로 설정 가능)
- attached 세션: `●` 초록색 / detached: `○` 흰색
- 세션명에 newline 포함 시 거부 (command injection 방지)

## 카테고리 시스템

세션명에서 `split_once(separator)`로 카테고리 추출:

| 세션명 | separator | 카테고리 |
|--------|-----------|----------|
| `bookalpi-web` | `-` | `bookalpi` |
| `homelab---mozzi` | `-` | `homelab` (첫 번째 `-` 기준) |
| `-scratch` | `-` | `other` (선행 separator) |
| `work` | `-` | `other` (separator 없음) |
| `proj_api` | `_` | `proj` |

- BTreeMap으로 그룹핑 → 알파벳순 정렬
- 카테고리 헤더에 `▾`/`▸` + 라벨 + 세션 수 표시
- Tab: 선택된 카테고리 접기/펼치기 (세션 항목 위에서도 부모 카테고리 동작)
- ←: 접기 (더블프레스 400ms 이내 시 전체 접기)
- →: 펼치기 (더블프레스 시 전체 펼치기)
- Enter (카테고리 헤더에서): 카테고리 포커스 모드 진입 (해당 카테고리만 표시)
- Esc: 카테고리 포커스 해제
- config에 미등록된 카테고리도 자동 감지, 라벨은 첫 글자 대문자화
- `--category <name>` CLI 옵션으로 시작 시 특정 카테고리만 필터링

## 검색

- `/`로 검색 모드 진입
- 타이핑하면 실시간 필터링 (대소문자 무시, substring 매칭)
- 매칭 결과 수 표시: `3/10`
- 카테고리 포커스 중이면 해당 카테고리 내에서만 검색
- Backspace로 글자 삭제
- Esc로 검색 취소 (검색 중이면 검색만 취소, 카테고리 포커스는 유지)
- crossterm 사용으로 ESC 딜레이 없음

## 프리뷰

- 선택한 세션의 active pane 내용을 하단에 표시
- `tmux capture-pane -pt <session> -S -100`으로 캡처
- 하단 N줄만 표시 (패널 높이에 맞춤)
- 선택 변경 시마다 갱신
- 캡처 실패 시 "(preview unavailable)" 표시

## 세션 관리

| 키 | 동작 |
|----|------|
| `c` | 새 세션 생성 (이름 입력 팝업) |
| `x` | 선택한 세션/카테고리 kill (확인 팝업, y/n) |
| `R` | 세션 이름 변경 (기존 이름 프리필된 입력 팝업) |

- 카테고리 헤더에서 `x` → 해당 카테고리의 모든 세션 일괄 kill
- 빈 이름 입력 시 무시

## Claude Code 상태 추적

### 상태 종류

| 상태 | 아이콘 | 색상 | 트리거 이벤트 |
|------|--------|------|---------------|
| Working | `*` | 노란색 | UserPromptSubmit, PreToolUse, PostToolUse |
| Waiting | `?` | 시안 | Notification |
| Done | `+` | 초록색 | Stop |
| Unknown | (없음) | - | 파일 없음 또는 stale |

### 동작 원리

1. Claude Code hook이 이벤트 발생 시 `muxdash hook <event>` 실행
2. hook 서브커맨드가 현재 tmux 세션명을 알아냄:
   - `$TMUX` 있으면 → `tmux display-message -p '#{session_name}'`
   - 없으면 → `$CLAUDE_SESSION_ID` 환경변수 (fallback: "nosession")
3. `/tmp/muxdash/<session>/current` 에 `<event>\t<timestamp>` atomic write (tmp + rename)
4. muxdash TUI가 갱신 시 전체 상태 디렉토리 스캔
5. stale 판단: Working/Waiting은 10분(600초) 경과 시 Unknown 처리. Done은 stale 없음.

### hook 설치

```bash
muxdash hook-install              # ~/.claude/settings.json 자동 감지
muxdash hook-install --settings <path>  # 경로 지정
```

- settings.json에 UserPromptSubmit, PreToolUse, Stop, Notification 4개 이벤트 등록
- 기존 muxdash hook 항목은 제거 후 재등록 (idempotent)
- 기존 다른 hook은 보존

```bash
muxdash hook-config   # settings.json에 추가할 JSON 출력 (수동 설정용)
```

### 헤더 범례

헤더 바 오른쪽에 `*work ?wait +done` 범례 상시 표시.

## 키바인딩

### Normal 모드

| 키 | 동작 |
|----|------|
| `↑`/`↓` | 선택 이동 |
| `Enter` | 세션: switch-client + zellij focus-next-pane / 카테고리 헤더: 포커스 |
| `/` | 검색 모드 진입 |
| `Tab` | 카테고리 접기/펼치기 |
| `←` | 접기 (x2: 전체 접기) |
| `→` | 펼치기 (x2: 전체 펼치기) |
| `r` | 강제 새로고침 |
| `c` | 새 세션 생성 |
| `x` | 세션/카테고리 kill |
| `R` | 세션 이름 변경 |
| `?` | 도움말 팝업 |
| `Esc` | 카테고리 포커스 해제 |
| `Ctrl+x` | 종료 (tmux detach + zellij quit) |

### Search 모드

| 키 | 동작 |
|----|------|
| 문자 입력 | 실시간 필터링 |
| `Backspace` | 글자 삭제 |
| `↑`/`↓` | 선택 이동 |
| `Enter` | 세션 전환 |
| `Esc` | 검색 취소 |

### Confirm Kill 모드

| 키 | 동작 |
|----|------|
| `y`/`Y` | 확인 (삭제 실행) |
| `n`/`N`/`Esc` | 취소 |

### Input 모드 (Create/Rename)

| 키 | 동작 |
|----|------|
| 문자 입력 | 이름 입력 |
| `Backspace` | 글자 삭제 |
| `Enter` | 확인 |
| `Esc` | 취소 |

### Help 모드

| 키 | 동작 |
|----|------|
| `Esc`/`?` | 닫기 |

## 종료 동작

`Ctrl+x` 또는 `handle_quit()`:
1. `tmux detach-client` 실행
2. `zellij action quit` 실행
3. TUI 루프 종료

tmux 세션은 보존됨.

## UI 구조

세로 3분할:

1. **헤더** (1줄): 왼쪽 ` muxdash [카테고리]`, 오른쪽 `*work ?wait +done`
2. **메인 영역**:
   - (검색 활성 시) 검색 바 (1줄): `/ query▏  3/10`
   - 세션 목록 (상단): 카테고리 헤더 + 세션 항목, 스크롤 지원
   - 프리뷰 (하단): 선택된 세션의 pane 캡처
3. **푸터** (1줄): 현재 모드의 키바인딩 또는 상태 메시지

### 색상

| 요소 | 색상 |
|------|------|
| 헤더/푸터 배경 | Cyan |
| 카테고리 헤더 | Magenta (Bold) |
| attached 세션 | Green |
| detached 세션 | White |
| 프리뷰 텍스트 | Yellow |
| 검색 바 | Cyan (Bold) |
| 확인 팝업 | Red |
| Claude Working | Yellow |
| Claude Done | Green |
| Claude Waiting | Cyan |

### 팝업

화면 중앙에 오버레이로 표시 (Clear + Block with Borders):
- Help: 60%x70% 크기, 키바인딩 목록
- Confirm Kill: 50%x30%, 세션명 + y/n 안내
- Input (Create/Rename): 60%x20%, `> input▏` 프롬프트

## CLI 인터페이스

```
muxdash                            # zellij 자동 감지 → 적절한 모드
muxdash --standalone               # 풀스크린 TUI (zellij 없이)
muxdash --category <name>          # 특정 카테고리만 표시
muxdash --config <path>            # 커스텀 config 경로
muxdash --inside                   # (내부용) zellij 패인 내부 실행

muxdash init                       # ~/.config/muxdash/config.toml 기본값 생성
muxdash hook <event>               # Claude Code hook 실행 (상태 기록)
muxdash hook-install [--settings]  # settings.json에 hook 등록
muxdash hook-config                # hook 설정 JSON 출력 (수동 설정용)
```

## Config

경로: `~/.config/muxdash/config.toml`

```toml
# 카테고리 구분자 (세션명의 첫 번째 이 문자 기준으로 split)
separator = "-"

# 세션 목록 갱신 주기 (ms)
refresh_interval_ms = 2000

# 카테고리 정의 (선택사항, 없으면 자동 감지 + 첫 글자 대문자화)
[categories.bookalpi]
label = "Bookalpi"

[categories.homelab]
label = "HomeLab"
```

- config 파일 없으면 기본값으로 동작
- 부분 설정 가능 (없는 필드는 기본값)
- `muxdash init`으로 기본 config 생성 (이미 존재하면 에러)

## tmux 통신

trait `TmuxClient`로 추상화:

```
list_sessions()    → Vec<Session>      # 세션 목록
switch_client(target)                  # 세션 전환
capture_pane(target, lines) → String   # 프리뷰 캡처
new_session(name)                      # 세션 생성
kill_session(name)                     # 세션 삭제
rename_session(old, new)               # 이름 변경
```

- `RealTmuxClient`: 실제 tmux CLI 호출
- `FakeTmuxClient`: 테스트용 mock (호출 기록, 고정 응답)
- 세션명 validation: 빈 문자열, newline 포함 시 거부

## zellij 통신

- 레이아웃: KDL 형식 임시 파일 생성
- 포커스 이동: `zellij action focus-next-pane`
- 종료: `zellij action quit`

## 테스트 전략

1. **Unit test**: `FakeTmuxClient`로 App 로직 전체 테스트
   - 세션 선택/이동, 카테고리 접기/펼치기, 검색, 생성/삭제/이름변경
   - 카테고리 추출 엣지케이스 (선행 separator, multi-char separator 등)
   - 검색 필터링, SearchState 생명주기
   - Config 파싱, 기본값, 부분 설정
   - 세션명 validation
   - Claude 상태 파싱, stale 판단
   - hook merge idempotency
   - Layout 생성

2. **Snapshot test**: `ratatui::TestBackend` + `insta` crate
   - normal view, search mode, collapsed category, help popup
   - confirm kill, create session, selected session, empty sessions

## 파일 구조

```
muxdash/
├── Cargo.toml
├── spec.md
├── scripts/
│   └── release.sh          # cargo build --release + ~/.local/bin에 복사
├── src/
│   ├── lib.rs              # 모듈 re-export
│   ├── main.rs             # CLI (clap), 이벤트 루프, 키 핸들러, 한글 매핑
│   ├── app.rs              # App 상태, 모드, 비즈니스 로직
│   ├── ui.rs               # ratatui 렌더링 (헤더, 목록, 프리뷰, 푸터, 팝업)
│   ├── tmux.rs             # TmuxClient trait + Real/Fake 구현
│   ├── config.rs           # TOML config 파싱
│   ├── category.rs         # 카테고리 추출/그루핑/필터링
│   ├── search.rs           # 검색 상태 + 필터 로직
│   ├── status.rs           # Claude 상태 읽기/쓰기, hook 실행, settings.json merge
│   └── launcher.rs         # zellij layout 생성 + 실행
└── tests/
    ├── snapshot_test.rs     # UI 스냅샷 테스트
    └── snapshots/           # insta 스냅샷 파일들
```

## 기술 스택

- Language: Rust (edition 2021)
- TUI: ratatui 0.29 + crossterm 0.28
- CLI: clap 4 (derive)
- Config: serde 1 + toml 0.8
- JSON: serde_json 1
- Paths: dirs 6
- Temp files: tempfile 3
- Snapshot testing: insta 1
- Build: single static binary, `~/.local/bin`에 배포

## 릴리스

```bash
./scripts/release.sh
# → cargo build --release
# → cp target/release/muxdash ~/.local/bin/muxdash
```
