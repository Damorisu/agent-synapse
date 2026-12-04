# agent-synapse 명세

작성 2026-12-01 · 상태: 초안 v2 (화면 실측·스크롤·투명성·형상관리 보강)

## 1. 목적

claude가 `orch`로 codex·agy에게 일을 맡기고 결과를 받아 검증하는 과정을 **실시간으로 보고, 끝난 뒤에도 찾아볼 수 있게** 하는 Rust TUI. tokendex처럼 Ghostty 분할 창에 띄워 둔다.

지금의 문제:

| 무엇 | 어디에 있나 | 문제 |
|---|---|---|
| 지시·결과·로그 | `<프로젝트>/.runs/<역할>.{in.md,out.md,log}` | `orch close`가 지운다. 실패한 역할만 남는다 |
| 스크린샷 | `~/Pictures/agent-shots/<프로젝트>/<날짜>/` | 7일 뒤 지워진다. 어느 실행의 사진인지 이름으로만 안다 |
| 워커가 한 일 | `~/.codex/sessions/**/rollout-*.jsonl`, agy 대화 db | 실행과 연결되지 않는다. 사람이 읽기 어렵다 |
| claude가 맡긴 이유·보고 | `~/.claude/projects/<slug>/<세션>.jsonl` | 실행과 연결되지 않는다 |

synapse는 이 조각들을 **작업 하나의 대화 스레드**(사용자 요청 → claude 판단 → 지시 → 워커 단계 → 결과 → claude 보고)로 엮어 보여 준다.

## 2. 범위

| 포함 (v1) | 제외 |
|---|---|
| orch로 실행한 작업·실행의 전 과정 | 에이전트에게 지시 보내기·중단 (synapse는 읽기 전용) |
| 지휘 claude 세션의 사용자 요청·claude 텍스트 | claude 생각(thinking) 블록, 일반 대화 전체 |
| codex 워커의 메시지·명령·파일 수정·토큰 | API 정가 환산 (tokendex의 일) |
| agy 워커의 결과·로그, 대화 추정 연결 | 원격 동기화, 웹 화면 |
| 스크린샷 보존·열기 | Claude 세션 간 메시지(SendMessage) |

## 3. 용어

| 용어 | 뜻 |
|---|---|
| 프로젝트 | orch를 실행한 폴더 (절대 경로) |
| 작업 (job) | 작업 탭 하나. 새 작업 탭을 연 `orch run`부터 `orch close`까지. 이름은 `orch run`의 `<작업명>` |
| 실행 (run) | 워커 하나의 실행. 역할·에이전트·지시·결과·로그·종료 코드·사진 |
| 시도 | 같은 작업에서 같은 역할을 다시 실행한 순번 (1부터) |
| 지휘 세션 | orch를 부른 claude 세션 (`CLAUDE_CODE_SESSION_ID`) |
| 참여자 | 사용자, claude, codex, agy, orch |
| 메시지 | 스레드의 한 항목. 보낸 쪽 → 받는 쪽, 시각, 내용 |

## 4. 구조

```
사용자 ─▶ claude (메인 탭) ──orch run──▶ codex / agy (작업 탭 분할)
                 │                              │
                 └──────── orch (기록 훅) ───────┘
                               │ 한 줄씩 추가, 본문은 복사
                               ▼
          ~/.agent-synapse/journal/*.jsonl  +  archive/
                               │ 읽기 전용, 증분
                               ▼
          synapse (TUI · show · json)
                               ▲ 읽기 전용 연결
   ~/.claude/projects · ~/.codex/sessions · agy db · ~/Pictures/agent-shots
```

원칙:

1. **기록은 orch가 쓰고 synapse는 읽기만 한다.** synapse가 꺼져 있어도 기록은 쌓인다. synapse가 죽어도 orch는 영향을 받지 않는다. 예외는 사용자가 직접 부르는 `synapse import`·`prune`이며, 이것도 synapse 자신의 기록 폴더에만 쓴다.
2. **기록은 사람이 읽을 수 있는 파일**(JSONL·Markdown·원본 로그)이다. TUI 없이 `less`나 Finder로도 볼 수 있다.
3. **다른 도구의 폴더에는 아무것도 쓰지 않는다.** `~/.claude`, `~/.codex`, `~/.gemini`는 읽기만 한다. 인증 파일은 읽지 않는다.
4. **기록 실패가 작업을 막지 않는다.** 훅의 모든 실패는 삼키고, orch의 종료 코드와 출력은 바뀌지 않는다.

## 5. 기록 계층 (orch 수정)

### 5.1 방식 결정

| 방식 | 장점 | 문제 |
|---|---|---|
| synapse가 `.runs/` 감시 | orch 수정 없음 | 감시할 프로젝트 목록이 없다. synapse가 꺼져 있으면 `close` 때 잃는다. 파일 감시 의존성 필요 |
| codex 세션 로그 역추적 | 과거 기록 복원 | 역할·작업명·실패·agy를 알 수 없다 |
| **orch가 직접 기록 (채택)** | 정확, 데몬 없음, 항상 기록 | orch(`AI_DOC/bin/orch`)에 약 60줄 추가 |

역추적은 과거 기록 가져오기(`synapse import`, 단계 5)에만 쓴다.

### 5.2 orch에 넣을 것

- 저장 위치: `SYN=${AGENT_SYNAPSE_HOME:-$HOME/.agent-synapse}`. 처음 쓸 때 `umask 077`로 만든다.
- 끄기: `AGENT_SYNAPSE=0`이면 훅이 아무것도 하지 않는다.
- `syn_event <kind> [jq 인자...]`: `jq -nc`로 한 줄을 만들어 `$SYN/journal/YYYY-MM.jsonl`에 `>>`로 붙인다. orch는 이미 `jq`를 쓴다(quota).
  - 한 줄은 4KB 미만으로 유지한다. 일반 파일의 동시 append는 PIPE_BUF 원자성 보장이 없으므로 journal 쓰기는 별도 잠금으로 직렬화한다. 본문은 줄에 넣지 않고 archive 파일로 복사한다. 자유 텍스트(작업명, 오류 문구)는 200자로 자른다.
  - 훅은 서브셸에서 실행하고 호출 전체를 `>/dev/null 2>&1 || true`로 감싼다. `umask`·변수·종료 상태가 orch에 새지 않게 한다.
- 작업 ID: 새 작업 탭을 열 때마다 `YYYYMMDD-HHMMSS-<4자리 16진>`을 만들어 `.runs/.job`에 저장한다. 같은 탭에 분할로 붙는 실행은 이 값을 쓴다. `.runs/.tab`이 버려지고 새 탭을 열면 새 작업 ID를 만든다.
- 실행 ID: `<작업ID>.<역할>.<시도>`. `cmd_run`이 잠금 안에서 만들고 창의 initial input 명령줄 인자로 넘긴다(`orch _exec <역할> <에이전트> <실행ID>`). 파일(`.rid`)로 넘기면 같은 역할을 연달아 띄울 때 앞 실행이 뒤 실행의 ID를 읽을 수 있다.
- 같은 역할 동시 실행: orch는 막지 않지만 `.runs/<역할>.*`를 함께 쓰므로 지금도 결과가 섞인다. 훅은 orch 동작을 바꾸지 않는다. archive는 실행 ID별 파일이라 서로 덮지 않지만, `exec_end`가 복사한 `out.md`·`log`는 다른 실행의 것일 수 있다. synapse는 이 경우를 `겹침`으로 표시한다(6.2).
- archive 폴더: `archive/<프로젝트 이름>~<경로 해시 6자>/<작업ID>/`. 프로젝트 이름은 폴더 이름에서 `[A-Za-z0-9._-]` 밖의 글자를 `_`로 바꾼 것, 해시는 절대 경로의 `shasum` 앞 6자. 같은 이름의 다른 폴더(예: `productivity-app` 두 곳)가 섞이지 않게 한다. 이벤트에 archive 경로를 그대로 적어 synapse가 이 규칙을 다시 계산하지 않게 한다.

### 5.3 훅 위치와 이벤트

| orch 지점 | kind | 하는 일 |
|---|---|---|
| `cmd_quota` | `quota` | 5시간·7일 사용률, 단계 |
| `cmd_run`, 새 탭 생성 호출 직전 | `job_open` | 작업 ID 준비, 작업명. 생성 실패는 `error`로 남긴다 |
| `cmd_run`, 새 탭·분할 생성 호출 직전 | `run_start` | 잠금 안에서 시도 번호·실행 ID 기록, `in.md`·`.img` 복사. initial input으로 `_exec`가 즉시 시작되므로 창 생성 전에 준비한다. `git` 상태를 적는다 |
| `cmd_exec`, 워커 실행 직전 | `exec_begin` | 창의 pid |
| `cmd_exec`, 촬영까지 끝난 뒤 | `exec_end` | 종료 코드, 소요 초, `out.md`·`log` 복사, codex 세션 ID, 완료 사진 경로, `git` 상태 |
| `cmd_fail`, `.fail` 생성 직후 | `run_fail` | 역할·실행 ID. 원래 종료 코드는 인자로 받지 않으므로 `exec_end`에서 얻는다 |
| `cmd_wait` 끝 | `wait_done` | 종료 코드, 30분 초과 여부, 역할별 결과 |
| `cmd_close`, 각 정상 반환 직전 | `job_close` | 삭제 전에 작업 ID·실패 파일 보존 여부를 보관한다. `.runs` 없음·전체 삭제의 조기 반환도 처리한다 |
| `cmd_shot`, `sips` 성공 후 경로 출력 전 | `shot` | 이름, 경로. archive의 `shots/`에 하드링크(실패 시 복사). 작업 밖 촬영이면 `job`은 null |
| `die`, 기존 stderr 출력·`exit 1` 전 | `error` | 하위 명령과 오류 문구. 기존 출력·종료 코드를 보존하고 훅 안에서는 `die`를 부르지 않는다 |

- 현재 orch에는 이 훅이 없다. `cmd_run`은 `run/close` 잠금 안에서 창을 만들고, `cmd_exec`는 별도 프로세스에서 실행된다. journal 잠금은 이 잠금과 분리한다.
- `cmd_wait`의 실행 역할 없음 조기 반환도 `wait_done`을 남긴다. 30분은 `wait` 호출부터의 대기 한도이며 워커 실행 제한이 아니다.
- `git` 상태: `{head, branch, upstream, dirty}`. 각각 `git rev-parse HEAD`, `git branch --show-current`, `git rev-parse @{u}`, `git status --porcelain` 줄 수다. 저장소가 아니거나 명령이 실패한 값은 null이다. 실행 전후 `head`를 비교해 그 실행이 만든 커밋을 찾는다(6.5).
- codex 세션 ID는 워커 로그의 `session id: <uuid>` 줄에서 읽는다(codex 0.160.1 출력으로 확인).
- `cmd_exec`의 완료 촬영은 `self shot` 출력(사진 경로)을 받아 `exec_end`에 함께 적고, 성공한 경로는 기존처럼 표준 출력에 다시 출력한다. 촬영 실패는 워커 종료 코드를 바꾸지 않는다.
- 워커 창이 강제로 닫히면 `exec_end`가 오지 않는다. 이 판정은 synapse가 한다(6.2).

### 5.4 이벤트 형식

공통 필드:

| 필드 | 형식 | 비고 |
|---|---|---|
| `v` | 1 | 형식 버전 |
| `ts` | 숫자 | `jq`의 `now` (epoch 초, 소수 포함) |
| `kind` | 문자열 | 5.3 표 |
| `project` | 문자열 | `$PWD` |
| `job` | 문자열 / null | `.runs/.job` |
| `claude_session` | 문자열 / null | `$CLAUDE_CODE_SESSION_ID`. 워커 창 안(`_exec`)에서는 null |

예:

```json
{"v":1,"ts":1764597708.394,"kind":"run_start","project":"/Users/me/projects/demo","job":"20261201-230148-a1f3","claude_session":"4b1d9e2c-…","run":"20261201-230148-a1f3.git.1","role":"git","agent":"codex","job_name":"v1.2.0 릴리스","attempt":1,"archive":"/Users/me/.agent-synapse/archive/demo~3f9c21/20261201-230148-a1f3","in_bytes":2137,"images":0,"git":{"head":"9e1f2a0…","branch":"main","upstream":"9e1f2a0…","dirty":0}}
{"v":1,"ts":1764597972.110,"kind":"exec_end","project":"/Users/me/projects/demo","job":"20261201-230148-a1f3","claude_session":null,"run":"20261201-230148-a1f3.git.1","rc":0,"secs":262,"out_bytes":812,"log_bytes":9292,"codex_session":"0f3c9a7e-2d41-4c8b-9e6a-5b7d1c2e3f40","shot":"/Users/me/Pictures/agent-shots/demo/20261201/230612-git-done.png","git":{"head":"d3c52d8…","branch":"main","upstream":"d3c52d8…","dirty":0}}
```

### 5.5 저장 구조

```
~/.agent-synapse/                       (0700)
├── journal/2026-12.jsonl               이벤트, 월별, 덧붙이기만 한다
├── journal/import.jsonl                synapse import 결과 (지우고 다시 만들 수 있다)
├── archive/<프로젝트>~<해시>/<작업ID>/
│   ├── git.1.in.md                     지시 (claude → 워커)
│   ├── git.1.out.md                    결과 (워커 → claude)
│   ├── git.1.log                       codex: 전체 출력 / agy: 표준 오류
│   ├── git.1.img                       첨부 이미지 목록 (있을 때)
│   └── shots/230612-git-done.png       하드링크
└── cache/                              synapse 색인. 지워도 다시 만든다
```

- 실행 중에는 synapse가 프로젝트의 `.runs/<역할>.log`를 직접 따라 읽는다(codex는 `tee`로 실시간 기록). 끝난 뒤에는 archive를 읽는다.
- 보관 기간은 무기한이다. `synapse prune`으로 직접 줄인다.

## 6. synapse 데이터 처리

### 6.1 읽기

- 시작할 때 `journal/*.jsonl`을 모두 읽어 메모리에 작업·실행을 만든다. 이후 1초마다 파일별 offset·inode·크기를 기억해 **새로 붙은 줄만** 읽는다(tokendex `scan.rs` 방식).
- 개행이 없는 마지막 줄은 다음 갱신까지 보류한다. 깨진 줄은 건너뛰고 개수를 상태 줄에 표시한다.
- 본문·로그·연결 로그는 화면에 필요할 때만 읽고, 마지막으로 읽은 값을 캐시한다.

### 6.2 실행 상태

| 상태 | 판정 | 표시 |
|---|---|---|
| 대기 | `run_start` 후 `exec_begin` 없음 | `…` |
| 실행 중 | `exec_begin` 후 `exec_end` 없음, pid 살아 있음 | 스피너 + 경과 |
| 성공 | `exec_end.rc == 0`, `out_bytes > 0` | `✓` |
| 결과 없음 | `rc == 0`, `out_bytes == 0` | `! 결과 없음` |
| 실패 | `rc != 0` 또는 `run_fail` | `✗ rc N` |
| 중단 | `exec_end` 없이 `job_close`가 왔거나 pid가 사라짐 | `■ 중단` |
| 응답 없음 | `exec_begin` 후 30분 초과 (synapse 표시 기준) | `? 응답 없음` |

- pid 확인은 실행 중인 실행에만 10초마다 `ps -p <pid> -o pid=`로 한다.
- `job_open`·`run_start` 없이 뒤 이벤트만 있는 작업(훅 적용 전에 시작된 작업)도 버리지 않고 `기록 일부`로 표시한다.
- 앞 실행의 `exec_end` 전에 같은 작업·같은 역할의 `run_start`가 오면 두 실행 모두 상태 옆에 `겹침`을 붙이고, 스레드에 "결과·로그가 섞였을 수 있음"을 표시한다.
- 작업 상태는 실행들의 최악 상태다. `job_close`가 없고 실행 중인 것도 없이 30분이 지나면 `열림`으로 표시한다.

### 6.3 연결

| 대상 | 방법 | 정확도 |
|---|---|---|
| 지휘 claude 세션 | `claude_session` → `~/.claude/projects/*/<id>.jsonl` | 정확 |
| codex 워커 세션 | `codex_session` → `~/.codex/sessions/**/rollout-*-<id>.jsonl` 또는 `.jsonl.zst` | 정확 |
| agy 워커 대화 | agy `conversation_summaries.db`의 `workspace_uris`가 프로젝트와 같고, 대화 시각이 실행 구간과 겹침 | 추정 (화면에 `≈`) |
| 사진 | `exec_end.shot`, 같은 작업의 `shot` 이벤트 (같은 경로는 한 번만 보인다) | 정확 |

**codex 세션에서 뽑는 것** (`event_msg` 중 `payload.type == "item_completed"`의 `item`. 2026-12 codex 0.160.1 실데이터 rollout 전체로 확인):

| item.type | 스레드 단계 (기호) |
|---|---|
| `UserMessage` | 생략 (지시는 archive의 `in.md`를 쓴다) |
| `AgentMessage`, `phase == "commentary"` | 워커 메시지 첫 줄 (`»`) |
| `AgentMessage`, `phase == "final_answer"` | 생략 (`out.md`와 같은 결과라 결과 항목으로 보인다) |
| `CommandExecution` | `$ 명령` + 종료 코드 + 소요 (`exit_code`, `duration`은 `{secs, nanos}` 객체). `command` 배열에서 `-lc` 또는 `-c` 다음 인자를 읽고, 없으면 전체 명령을 표시한다. 성공한 단일 `sleep 숫자` 명령은 대기로 묶는다 |
| `FileChange` | 파일마다 `✎ 경로 (+추가 −삭제)`. `changes`는 `{경로: {type: add\|update\|delete, unified_diff}}`이고 증감은 diff의 `+`/`-` 줄 수다 |
| `ImageView` | `▣ 경로 봄` (워커가 사진을 직접 열어 봤다는 근거) |
| `Extension`, `kind == "clock.sleep"` | 이어진 대기를 `… 대기 N회` 한 줄로 묶는다 (`durationMs` 합) |
| `Extension`, `kind == "web.search"` | `◇ 웹 검색: 질의` |
| `McpToolCall` | `◇ 서버.도구` + 소요 |
| `Reasoning` | 보이지 않는다 |

- `turn_context`에서 모델·effort, `token_count`의 `total_token_usage.total_tokens` 마지막 값에서 실행 토큰을 얻는다(캐시 포함, tokendex와 같은 기준).
- 실행 중인 명령: `response_item`의 `custom_tool_call`·`function_call` 중 `*_output`이 아직 없는 마지막 호출의 `cmd`를 `⠋ 실행 중`으로 보인다. `task_complete`가 오면 지운다.
- 세션 찾기: 끝난 실행은 `exec_end.codex_session`, 실행 중에는 `.runs/<역할>.log` 앞부분의 `session id:` 줄. 파일은 실행 시작일 ±1일의 `sessions/YYYY/MM/DD`에서 먼저 찾고, 없으면 `sessions`·`archived_sessions` 전체 목록을 한 번 만들어 찾는다. `.jsonl.zst`는 풀어서 읽는다. 크기·수정 시각이 같으면 다시 읽지 않는다.
- 단계가 많으면 마지막 5개와 실패한 명령만 보이고 나머지는 구간마다 `▸ N개 접힘`으로 접는다. 세션을 찾으면 로그 꼬리 대신 단계를 보이고, 실패했는데 실패한 명령이 없으면 로그 꼬리도 함께 보인다.
- 결과 항목의 `근거`: `커밋 N (해시) · 명령 N (실패 M) · 사진 N · 토큰 N`.

**지휘 claude 세션에서 뽑는 것** (thinking 블록과 도구 입출력 본문은 화면에 보이지 않는다):

- 세션 파일: `run_start.claude_session` → `~/.claude/projects/*/<id>.jsonl` (`CLAUDE_CONFIG_DIR`). 증분으로 읽고, 한 줄에 내용 블록 하나씩 나오므로 (메시지 ID, 블록 전체 내용)으로 중복을 거른다.
- 사용자 말: `type == "user"`이고 `origin.kind == "human"`이며 `isMeta`가 아닌 줄(작업 끝남 알림 `task-notification`, `<system-reminder>`, `<command-…>` 제외). 작업 도중 보낸 말은 `attachment.type == "queued_command"`의 `prompt`다. 앞의 것만 턴 경계로 쓴다.
- 사용자 요청: 작업의 첫 `run_start` 직전의 마지막 사용자 말(도중에 보낸 말 포함).
- claude 판단: 그 요청(또는 같은 프로젝트의 이전 작업 시작) 뒤부터 첫 `run_start` 전까지의 assistant 텍스트 블록. 같은 구간의 `quota` 기록이 머리에 붙는다.
- claude 확인: 작업이 끝난 뒤부터 다음 턴(또는 같은 세션의 다음 작업) 전까지의 도구 호출 중, 입력에 그 실행의 `out.md` 경로(절대 경로, archive 경로, 또는 `.runs/<역할>.out.md`)가 있으면 `out.md 읽음`, `Read`로 그 작업의 사진 파일을 열었으면 `사진 N장 봄`. 상대 경로는 작업 프로젝트가 claude 세션의 작업 폴더(세션 파일이 있는 폴더 이름 = 경로의 영숫자 외 글자를 `-`로 바꾼 것)이거나 입력에 프로젝트 경로가 있을 때만 인정한다(동시에 도는 다른 프로젝트의 같은 역할과 섞이지 않게). 아무것도 없으면 `확인 기록 없음`.
- claude 보고: 같은 구간의 assistant 텍스트 블록.
- 세션 파일을 찾지 못하면(사람이 직접 orch를 부른 경우 등) 요청·확인 칸은 `claude 세션 연결 전`으로 보인다.

**agy**: 결과는 `out.md`, 로그는 `log`(표준 오류)로 보인다. 대화 연결은 단계 5의 추정 연결이다. agy 폴더에는 쓰지 않으며 SQLite는 `immutable=1`로 연다(tokendex 규칙과 같음).

### 6.4 검색

- `/` 찾기는 작업명·프로젝트, 스레드 항목 본문(요청·판단·지시·결과·보고), 워커 단계(명령·메시지·파일)에서 대소문자 무시 부분 문자열로 찾는다. 이미 메모리에 있는 스레드를 거르므로 별도 색인을 두지 않는다. 로그 본문은 찾지 않는다.
- 찾기가 켜져 있으면 목록 아래 테두리에 `찾기 "…" · N개 숨김`을 보이고, 스레드를 열면 처음 맞는 항목으로 간다. 작업 목록에서 `Esc`로 해제한다.

### 6.5 형상관리 연결

- 실행이 만든 커밋: `run_start.git.head`..`exec_end.git.head` 범위의 `git log --format=%h`(캐시). 근거 줄과 커밋 화면이 같은 값을 쓴다. 범위가 없거나 git 저장소가 아니면 `커밋 정보 없음`.
- 커밋 화면: 기록에 나온 프로젝트마다 `git log -n 200 --numstat`(증감), `git branch --show-current`, `@{u}`(없으면 `원격 없음`), `git rev-list --left-right --count @{u}...HEAD`(올릴·받을 수), `git status --porcelain` 줄 수를 10초마다 읽는다.
- 커밋마다: 실행 범위에 들면 `에이전트·역할 › 작업`(Enter로 그 스레드), 그 프로젝트의 첫 기록보다 앞서면 `기록 전`, 그 밖은 `작업 밖`. `@{u}`에서 도달 가능한 커밋이면 `↑ 올림`, 아니면 `로컬만`, 원격이 없으면 `—`.
- synapse가 부르는 git은 읽기 명령(`log`, `rev-parse`, `rev-list`, `branch`, `status`)뿐이고 `GIT_OPTIONAL_LOCKS=0`으로 실행해 저장소 잠금 파일을 만들지 않는다.

## 7. 화면

### 7.1 실제 사용 환경 (2026-12-01 실측)

SVG는 칸 9.6×22, 글꼴 16(2칸 글자 18), 둘레 여백 20으로 저장한다. 둥근 배경 밖은 투명하며 선·블록은 벡터로 그린다. 글자는 늘리지 않고 칸에 배치하며 표식·선 외 글자 대비는 두 테마에서 4.5:1 이상이다. 실행 칸은 실행 단위로 표시하고 나머지는 `+N`으로 요약하며 `겹침`을 남긴다.


사용자가 실제로 쓰는 작업 탭의 배치가 기준이다 (Ghostty AppleScript로 창과 tty를 찾고 `stty size`로 크기를 잼):

```
┌──────────────────────────┬────────────────────┐
│                          │ tokendex   93×17   │
│ claude                   ├────────────────────┤
│ 121×55                   │ synapse    93×37   │
│                          │ (지금은 빈 셸)      │
└──────────────────────────┴────────────────────┘
```

| 항목 | 값 | 설계에 주는 뜻 |
|---|---|---|
| 자리 | 오른쪽 아래 **93칸 × 37줄**, 바로 위에 tokendex 93×17 | **세로가 귀하다.** 작업 하나를 한 줄로 보이고 세부는 아래 요약 패널과 스레드로 넘긴다 |
| 이웃 | tokendex: 둥근 테두리 패널, 테두리 안의 제목, 맨 아래 `q quit · …` 키 줄 | 같은 패널·키 줄 형식을 써서 한 기둥처럼 보이게 한다 |
| 터미널 | Ghostty, `GitHub Light Default` 위에 배경 `#e8e2d2`, 글자 `#121212`, 투명도 0.8 | **밝은 배경이 기본**이다. 어두운 배경을 전제한 색(회색 칸, 짙은 선택 배경)을 쓰지 않는다 |
| 대비 | `minimum-contrast = 6` | Ghostty가 색 글자를 6:1까지 어둡게 바꾼다. 색으로 만든 위계는 무너지므로 **위계는 굵기·들여쓰기·기호로** 만든다 |
| 알림 | `desktop-notifications = false`, 벨 끔 | 알림은 화면 안 상태 표시로만 한다 |

- 설계 기준 크기: **93×37**. 함께 검사: 83×55(agent-synapse 탭 오른쪽), 60×20(최소), 80×30, 120×40, 220×60. 60칸 미만은 "창이 좁습니다 (60칸 이상)" 한 줄만 그린다.
- 넓은 창에서도 스레드 본문은 88칸에서 줄을 바꾼다. 남는 폭은 오른쪽 메타 정보에 쓴다.
- 37줄보다 낮으면(30줄 미만) 요약 패널을 숨기고 목록만 보인다.

**배치 열기:** `scripts/work`(설치: `~/.local/bin/work` 링크)를 나뉘지 않은 Ghostty 탭에서 입력하면 위 배치를 만든다. 왼쪽은 입력한 셸 그대로, 오른쪽 위는 `tokendex`, 오른쪽 아래는 `synapse`다. 오른쪽 93칸, tokendex 17줄이 되도록 실제 크기를 재며 맞춘다. tokendex는 여러 개가 켜져 있어도 agy 남은 양 조회 결과를 공유하므로(tokendex의 공유 캐시) 항상 옵션 없이 켠다. 이미 나뉜 탭, 160×40보다 작은 탭, Ghostty가 아닌 곳에서는 나누지 않고 이유를 알린다. 셸 시작 파일과 orch는 바꾸지 않는다.

### 7.2 투명성 원칙

1. **요약에는 언제나 원본이 붙어 있다.** 모든 항목에서 `o`로 원본(in.md, out.md, log, rollout, claude 세션, 사진)을 열고 `y`로 경로를 복사한다. `v`는 그 항목을 가공 없는 원문으로 바꿔 보여 준다.
2. **주장 옆에 근거를 둔다.** 워커 결과(out.md) 바로 아래에 `근거` 줄: 새 커밋 수와 해시, 실행한 명령 수(실패 수), 사진 수, 토큰. 커밋이 없으면 `커밋 0`으로 보인다.
3. **빈 곳을 숨기지 않는다.** 연결 실패, `기록 일부`, 추정(`≈`), `겹침`, `확인 기록 없음`을 글자로 적는다. 아무것도 없는 칸은 만들지 않는다.
4. **검증 단계를 보인다.** 워커가 끝난 뒤 claude가 결과 파일을 읽었는지, 사진을 봤는지(`claude 확인`) 스레드에 남긴다.
5. **누가 무엇을 바꿨는지 보인다.** 커밋마다 그 커밋을 만든 실행(역할·에이전트·작업)을 붙이고, 실행 밖에서 생긴 커밋은 `작업 밖`으로 표시한다(6.5).
6. **synapse는 아무것도 바꾸지 않는다.** 읽기 전용이다.

### 7.3 가독성 규칙

- 글자는 터미널 기본 전경색(`Color::Reset`)을 쓴다. 배경색은 쓰지 않는다. 선택은 왼쪽 막대 `▌`와 굵은 글자로 나타낸다.
- 패널은 tokendex처럼 둥근 테두리(`╭╮╰╯`)를 쓰고, 제목·상태는 테두리 줄 안에 넣는다. 맨 아래 한 줄은 키 안내다.
- 참여자 색(claude 주황, codex 파랑, agy 청록 — tokendex 팔레트)은 `●`·`▌` 같은 기호에만 쓴다. 사용자·orch는 기본색.
- 상태는 기호와 글자를 함께 쓴다: `✓` 성공, `✗ rc 1` 실패, `⠋` 실행 중, `! 결과 없음`, `■ 중단`, `? 응답 없음`, `≈` 추정, `~` 가져온 기록. 이모지는 쓰지 않는다.
- 보조 정보(크기, ID, 모델)는 회색 `#6e6e6e` 하나만 쓴다(밝은·어두운 배경 모두 4.5:1 이상). 꼭 읽어야 하는 정보에는 회색을 쓰지 않는다.
- 메시지 사이에 빈 줄 하나. 워커 단계(명령들)는 빈 줄 없이 붙인다.
- 한글은 2칸으로 계산해 줄을 바꾼다. 가능하면 공백에서 끊고, 경로·해시처럼 긴 낱말은 글자 단위로 끊는다. 글자 중간에서 자르지 않는다.
- 목록의 한 줄 미리보기는 `…`로 자르고, 스레드 본문은 6줄까지 보인 뒤 `▸ N줄 더`로 접는다.
- Markdown은 가볍게만 바꾼다: `#` 제목 → 굵게, `-`·`*` 목록 → `•`, 코드 블록 → 앞에 `│ `. 인라인 코드와 표는 원문 그대로 둔다.
- 시각: 오늘은 `23:01`, 그 전은 `12/01 23:01`. 날짜가 바뀌는 곳에 `── 12월 1일 화 ──` 구분선. 실행 중인 것만 경과 시간(`12:41`).
- 숫자: `31.5k`, `4m22s`, `2.1KB`.
- 빈 화면에는 할 일을 적는다: "아직 기록이 없습니다 · `synapse doctor`로 orch 훅을 확인하세요".

### 7.4 스크롤

긴 지시·로그를 읽는 중에 새 기록이 들어와도 화면이 튀지 않고, 지금 어디를 보는지 항상 알 수 있어야 한다.

| 동작 | 키 | 규칙 |
|---|---|---|
| 항목 이동 | `j`/`k`, `↓`/`↑` | 다음·이전 항목. 선택 항목은 위아래 3줄 여유를 두고 화면 안에 둔다 |
| 긴 항목 안 이동 | `j`/`k` | 선택 항목이 화면보다 크면 먼저 그 안을 줄 단위로 내려가고, 끝에 닿으면 다음 항목으로 간다 |
| 쪽 이동 | `Space`·`PgDn` / `b`·`PgUp` | 한 쪽(2줄 겹침). 선택은 화면 맨 위 항목으로 옮긴다 |
| 반 쪽 | `Ctrl-d` / `Ctrl-u` | |
| 처음·끝 | `g` / `G` | `G`는 따라가기를 다시 켠다 |
| 주요 항목 | `n` / `N` | 지시·결과·실패·사진·claude 보고만 골라 이동 (워커 단계는 건너뜀) |
| 실행 단위 | `{` / `}` | 이전·다음 실행의 지시로 |
| 마우스 휠 | | 3줄씩. `--no-mouse`면 끈다 |

- **따라가기**: 스레드가 맨 끝에 있으면 새 항목이 올 때 함께 내려간다. 위로 올라가 있으면 화면을 그대로 두고 아래에 `↓ 새 항목 3 · G`를 띄운다.
- **펼치기 고정**: `Enter`로 펼치거나 접을 때 그 항목의 제목 줄이 화면에서 같은 줄에 머문다.
- **위치 표시**: 오른쪽 테두리 위의 스크롤 막대(`┃`), 아래 테두리의 `5/11`(항목 번호/전체).
- **고정 머리**: 작업 제목·요약은 위 테두리에 있어 움직이지 않는다. 선택 항목의 머리 줄이 위로 밀려 나가면 그 머리 줄을 패널 첫 줄에 고정해 보여 준다.
- **돌아가기**: 목록 ↔ 스레드를 오가도 목록의 선택·스크롤과 작업별 스레드 위치를 기억한다(실행하는 동안).
- **로그 보기** (`l`): 선택 항목에서 가장 가까운 워커 작업의 로그(실행 중이면 `.runs/<역할>.log`, 끝나면 archive). 줄 번호, 마지막 2,000줄, `F` 끝 따라가기(1초마다 다시 읽음), `o`·`y`. 로그 안 찾기는 아직 없다.
- **글자 복사**: 마우스를 잡아도 Ghostty에서 `Shift`+끌기로 고를 수 있다. `y`는 선택 항목 원본 경로, `Y`는 스레드 전체(Markdown)를 `pbcopy`로 복사한다.

### 7.5 작업 목록 (기본 화면)

93칸 모형 (37줄 중 일부):

```
╭ synapse · 작업 · 7일 ───────────────────────────────── ● 실행 중 2 · ✗ 1 · 23:14 ╮
│    시작   작업                              실행                    시간   토큰 │
│ ⠋  23:12  notes-cli › 명세 검토             review·codex docs·agy   1:03   6.1k │
│           └ review  $ cargo test --release                                       │
│           └ docs    자료를 읽는 중                                               │
│ ⠋  23:01  weather-app › 릴리스 v1.2         git·codex              12:41  18.2k │
│           └ git     $ gh run list --branch main --limit 1                        │
│ ── 12월 1일 화 ───────────────────────────────────────────────────────────────── │
│▌✓  21:06  weather-app › UI 정리             ui·codex               4m22s  31.5k │
│ ✗  20:40  notes-cli › 요금표 조사           research·agy ✗ rc 1     0:31   2.0k ┃
│ ✓  19:12  photo-sorter › 중복 사진 찾기     impl·codex review·codex 11m15s 58.2k │
╰ 3/14 ─────────────────────────────────────────────────── 프로젝트 전체 · 7일 ╯
╭ weather-app › UI 정리 ──────────────────────────────────────── Enter 스레드 ╮
│ 요청  사용자    하단 탭 간격이 좁아 보여. 넓혀 줘                              │
│ 지시  claude    # 하단 탭 간격 조정 · 하단 탭 간격을 8에서 12로 바꾸고…        │
│ 결과  codex ✓   하단 탭 간격을 12로 바꾸고 커밋했다.                           │
│ 근거  커밋 2 (a1b2c3d e4f5a6b) · 명령 14 (실패 1) · 사진 1                     │
│ 확인  claude    out.md 읽음 · 사진 1장 봄                                       │
╰──────────────────────────────────────────────────────────────────────────────╯
↑↓ 선택 · Enter 스레드 · Tab 커밋 · p 프로젝트 · a 에이전트 · s 상태 · ? 도움 · q 종료
```

- 위 패널: 작업 한 줄 = 상태, 시작 시각, 프로젝트 › 작업명, 실행들(역할·에이전트), 소요, 토큰. 좁아지면 토큰 → 실행 → 시작 순으로 뺀다.
- 실행 중인 작업은 맨 위에 두고, 실행마다 `└ 역할  마지막 단계` 줄을 붙여 실시간으로 바꾼다.
- 아래 패널: 선택한 작업의 흐름 요약 다섯 줄(요청·지시·결과·근거·확인). 스레드를 열지 않고도 무엇을 시켰고, 무엇이 나왔고, 근거가 있는지, claude가 확인했는지 보인다. 없는 칸은 `기록 없음`으로 적는다.
- 테두리 아래쪽 왼편에 위치(`3/14`), 오른편에 켜진 필터. 필터가 켜져 있으면 숨겨진 작업 수도 적는다(`필터로 9개 숨김`).
- 스크롤 막대는 오른쪽 테두리 위에 `┃`로 그린다(칸을 더 쓰지 않음).

### 7.6 스레드 (작업 상세)

```
╭ ‹ weather-app › UI 정리 ──────────────────────── ✓ 1/1 · 4m22s · 31.5k · 커밋 2 ╮
│ 사용자 → claude                                                           21:00 │
│   하단 탭 간격이 좁아 보여. 넓혀 줘                                             │
│                                                                                 │
│ claude                                                                    21:01 │
│   UI 수정은 codex에게 맡긴다. (5h 14% → 단계 1)                                 │
│                                                                                 │
│▌claude → codex · ui                                                  21:01 지시 │
│▌  하단 탭 간격 조정                                                             ┃
│▌  하단 탭 간격을 8에서 12로 바꾸고, 바꾼 뒤 80칸과 140칸에서 스크린샷을 남긴다. ┃
│▌  ▸ 14줄 더                                                                     │
│                                                                                 │
│ codex · ui 작업                                                     21:01–21:05 │
│   gpt-6.1-sol · low                                                             │
│   $ rg -n "tab_gap" src                                                ✓ 0.2s   │
│   $ cargo test --release                                       ✗ 101 · 41.0s   │
│   $ cargo test --release                                           ✓ 38.2s     │
│   ▸ 명령 9개 더                                                                 │
│                                                                                 │
│ codex → claude · ui                                               21:05 ✓ rc 0 │
│   하단 탭 간격을 12로 바꾸고 커밋했다.                                          │
│   근거  커밋 2 · 명령 14 (실패 1) · 사진 1                                      │
╰ 20261201-210112 · 단계 1 ────────────────────────────────────────────── 4/11 ╯
j/k 항목 · Space 쪽 · n 주요 · Enter 펼침 · v 원문 · Esc 목록 · ? 도움 · q 종료
```

- 항목 머리 줄: 왼쪽에 `보낸 쪽 → 받는 쪽 · 역할`, 오른쪽에 시각과 종류. 본문은 2칸 들여 쓴다.
- 워커 단계는 마지막 5개와 실패한 명령을 보이고 나머지는 `▸ 명령 N개 더`로 접는다. `sleep`·입력 대기 같은 반복은 `… 대기 N회`로 묶는다.
- 사진(`▣ 이름`), `claude 확인`, orch 정리, `claude → 사용자` 보고가 이어진다. `claude 확인`이 없으면 `확인 기록 없음`으로 보인다.

### 7.7 커밋

```
╭ synapse · 커밋 · weather-app ────────────────── main · origin/main과 같음 · 바뀐 파일 0 ╮
│ ── 12월 1일 화 ───────────────────────────────────────────────────────────────────── │
│▌d3c52d8  feat: widen bottom tab gap           codex·ui › UI 정리         +5 −1  ↑ 올림 │
│ e4f5a6b  test: cover tab gap at 80 columns    codex·ui › UI 정리        +12 −0  ↑ 올림 │
│ 7a1e9f0  fix: typo in README                  작업 밖                    +1 −1  로컬만 │
╰ 1/24 ──────────────────────────────────────────────────────────── p 프로젝트 ╯
↑↓ 선택 · Enter 그 작업 스레드 · Tab 작업 · p 프로젝트 · ? 도움 · q 종료
```

- 한 프로젝트씩 본다(`p`로 바꿈). 제목 줄 오른쪽에 브랜치, 원격과의 차이, 커밋 안 된 파일 수.
- `Enter`는 그 커밋을 만든 작업의 스레드로 간다. `작업 밖` 커밋이면 상태 줄에 그렇게 알린다.

### 7.8 키

| 키 | 범위 | 동작 |
|---|---|---|
| `q` / `Ctrl-C` | 전체 | 종료 |
| `Esc` / `‹` | 전체 | 뒤로 (최상위면 아무것도 안 함) |
| `Tab` / `Shift-Tab` | 전체 | 작업 ↔ 커밋 |
| `?` | 전체 | 도움말 |
| `r` | 전체 | 다시 읽기 |
| `/` | 전체 | 찾기 |
| `p` | 전체 | 프로젝트: 전체 → 현재 폴더 → 기록 있는 프로젝트들 |
| `a` | 작업 | 에이전트: 전체 / codex / agy |
| `s` | 작업 | 상태: 전체 / 실행 중 / 성공 / 실패 |
| `F` | 전체 | 자동 따라가기: 새 작업이 시작되면 그 스레드를 연다 |
| 7.4 표의 키 | 목록·스레드 | 이동 |
| `Enter` | 목록 / 스레드 | 열기 / 펼치기·접기 |
| `o` `y` `Y` `v` `l` | 스레드 | 원본 열기, 경로 복사, 전체 복사, 원문 보기, 로그 |

- 알림은 화면 안에서만 한다: 실행이 실패하면 위 테두리의 `✗ N`이 늘고, 작업이 끝나면 3초 동안 키 줄 자리에 `✓ 릴리스 v1.2 끝남`을 보인다.

## 8. 명령

| 명령 | 동작 |
|---|---|
| `synapse` | 실시간 TUI |
| `synapse --here` | 현재 폴더 프로젝트만 |
| `synapse --follow` | 자동 따라가기를 켠 채 시작 (분할 창 상시 사용용) |
| `synapse --no-mouse` | 마우스 휠을 끈다 (터미널 기본 글자 선택을 그대로 쓴다) |
| `synapse --once [--view jobs\|thread\|commits] [--job <ID>] [--size WxH]` | 한 화면을 텍스트로 출력하고 종료 |
| `synapse --screenshot <F.svg> [--theme light\|dark]` | 한 화면을 SVG로 저장. 기본 크기 93×37, 기본 테마는 실측 밝은 테마(배경 `#e8e2d2`, 글자 `#121212`) |
| `synapse --json` | 작업·실행 스냅샷 JSON |
| `synapse --demo` | 합성 데이터만 사용. `--once`·`--screenshot`과 함께 쓰면 현지 2026-12-01 21:40 고정 시각 |
| `synapse show [--demo] [<작업ID>\|<실행ID>\|<작업명>\|last]` | 스레드를 Markdown으로 출력 (`less`, 에이전트 확인용). 기본 `last` |
| `synapse import [--dry-run]` | 과거 codex exec 세션을 가져온 작업으로 더한다 (`journal/import.jsonl`, `archive/imported/<세션>/`, 다시 실행하면 새로 만든다) |
| `synapse prune --older-than <N>d [--shots-only] [--dry-run]` | 오래된 archive 정리 |
| `synapse doctor` | orch 훅 설치, jq, 기록 폴더 권한, 이벤트 수·마지막 이벤트, archive 크기, codex·claude 세션 위치 점검. 문제가 있으면 종료 코드 1 |

- 환경 변수: `AGENT_SYNAPSE_HOME`(저장 위치), `AGENT_SYNAPSE=0`(orch 기록 끄기).
- 에이전트는 실시간 TUI를 띄우지 않는다(종료할 수 없다). 화면 확인은 `--once`, `--screenshot`, 렌더 테스트로 한다.
- `synapse show last`는 claude가 워커의 결과를 `out.md`보다 자세히 확인할 때 쓸 수 있다.
- `import`는 `sessions`·`archived_sessions`(`.zst` 포함)에서 `session_meta.originator == "codex_exec"`인 rollout을 작업 하나·실행 하나로 바꾼다. 역할은 알 수 없어 `worker`, 작업명은 지시 첫 줄, 지시는 첫 `UserMessage`, 결과는 `final_answer`(없으면 마지막 메시지), `task_complete`가 있으면 rc 0, 없으면 중단. 실제 기록(`exec_end.codex_session`)에 있는 세션은 건너뛴다. 세션 메타의 계정 정보는 읽지 않는다. 화면에서는 `~ 프로젝트 › 작업 (가져옴)`으로 보이고 codex 단계·토큰은 그대로 연결된다. 파일은 0600, 폴더는 0700.
- `prune`은 archive의 작업 폴더 이름(`YYYYMMDD-HHMMSS-…`, 가져온 것은 수정 시각)으로 오래된 것을 고른다. 기록(journal)은 지우지 않는다. 심볼릭 링크인 archive·프로젝트·작업·사진 폴더는 정리하지 않는다.

## 9. 코드 구조

Rust 2024, 바이너리 이름 `synapse`. 인자 처리는 직접 만든다.

| 파일 | 역할 |
|---|---|
| `src/main.rs` | 인자 처리, 하위 명령 |
| `src/model.rs` | `Event`, `Job`, `Run`, `RunState`, `Item`(스레드 항목), `Actor` |
| `src/journal.rs` | JSONL 증분 읽기 (offset·inode·크기, 보류 줄) |
| `src/store.rs` | 이벤트 → 작업·실행 상태 기계, 실행 중 판정, 스레드 조립. archive·실행 중 로그 읽기(크기·수정 시각 캐시, 256KB 꼬리), 실행 전후 `head` 사이 커밋(`git log`, 캐시), pid 확인(10초 캐시). `Source`(데모/실데이터) |
| `src/show.rs` | `synapse show`의 Markdown, `--json` 스냅샷 |
| `src/prune.rs` | archive 정리 |
| `src/link/codex.rs` | rollout(`.zst` 포함) → 단계·토큰·모델, 세션 파일 찾기(날짜 폴더 → 전체 목록), 크기·수정 시각 캐시 |
| `src/link/claude.rs` | 지휘 세션 증분 읽기, 사용자 말·텍스트·도구 호출 추출, 요청·판단·확인·보고 구간 계산 |
| `src/link/agy.rs` | 대화 db 추정 연결 (`immutable=1`) |
| `src/link/git.rs` | 저장소 상태·최근 커밋·증감·올림 여부 (읽기 명령만, 10초 캐시). 실행별 커밋 범위는 `store.rs`가 구한다 |
| `src/text.rs` | 한글 폭 줄바꿈, Markdown 가볍게 바꾸기 |
| `src/search.rs` | 백그라운드 검색 |
| `src/import.rs`, `src/doctor.rs` | 하위 명령 |
| `src/demo.rs` | 합성 데이터 |
| `src/fmt.rs` | 시간·크기·토큰 표기 |
| `src/tui/{mod,draw,theme,screenshot}.rs` | 화면. 테마·SVG 저장은 tokendex에서 옮긴다 |
| `src/tui/scroll.rs` | 7.4 스크롤 규칙 (항목·줄 위치, 따라가기, 펼치기 고정) |
| `.github/workflows/ci.yml` | 빌드·테스트 (14절) |
| `scripts/shot.sh` | tokendex와 같은 증거 촬영 스크립트 |
| `orch/synapse-hook.patch` | orch 수정 원본(`diff -u`). 적용은 `AI_DOC` 저장소에 한다 |
| `orch/test-hook.sh` | 가짜 `codex`·`agy`·`osascript`·`screencapture`·`ps`로 orch 전체 흐름을 돌려 기록을 검사한다. 두 번째 인자로 원래 orch를 주면 출력이 같은지도 본다 |

의존성 (그 밖은 직접 만든다):

| crate | 이유 |
|---|---|
| `ratatui` (crossterm) | 터미널 그리기·입력. 직접 만들기에는 크다 |
| `serde_json` | JSONL과 rollout 파싱 (`serde` 파생은 쓰지 않는다) |
| `chrono` | 로컬 시간대 변환·날짜 경계 |
| `zstd` | 압축된 codex rollout. 압축 형식과 스트리밍 해제를 직접 구현하기에는 크다 |
| `rusqlite` (bundled) | agy 대화 db (단계 6에서 추가 예정) |
| `unicode-width` | 한글 폭 계산 |

쓰지 않는 것: `clap`(인자 직접 처리), `notify`(1초 폴링으로 충분), `regex`(부분 문자열 검색), `walkdir`·`dirs`(`std::fs`, `$HOME`).

## 10. 품질 기준

- 성능: 1년치 기록(작업 3,000, 실행 6,000)에서 시작 300ms 이하, 대기 중 CPU 1% 미만(release). 실측(2026-12-02, 작업 175개·codex 세션 194MB): `--json` 0.13초, 커밋 화면 0.22초. codex 세션은 캐시에 없는 것을 여러 스레드로 미리 읽고, 저장소 정보(git)는 커밋 화면에서 보는 프로젝트 하나만 읽는다.
- 안정성: 깨진 줄·없는 파일·형식이 바뀐 로그에서 패닉하지 않는다. 연결 실패는 그 항목만 비운다.
- 보안: 저장 폴더 0700. 인증 파일을 읽지 않는다. 공개 저장소·README에는 `--demo` 화면만 넣는다(실제 프로젝트·지시 본문 금지).
- 빌드 경고 0개.

## 11. 테스트·검증

| 대상 | 방법 |
|---|---|
| `journal.rs` | 잘린 줄, 덧붙이기, 파일 교체(inode 변경), 월 경계 |
| `store.rs` | 6.2 표의 모든 상태 전이, 같은 역할 재시도, 닫히지 않은 작업 |
| `link/codex.rs` | 합성 rollout fixture (`.jsonl`, `.jsonl.zst`, 옛 형식). 실데이터는 저장소에 넣지 않는다 |
| `link/claude.rs` | 합성 세션 fixture: 사용자 요청·판단·보고 구간 경계 |
| 화면 | 모든 뷰 × 93x37(실측), 83x55, 60x20, 80x30, 120x40, 220x60 렌더 테스트 (넘침·패닉 없음, 한글 폭) |
| 스크롤 | 7.4 규칙: 3줄 여유, 긴 항목 안 이동, 펼치기 고정, 따라가기·`↓ 새 항목`, 주요 항목 이동 |
| 테마 | `scripts/shot.sh`는 SVG를 Chrome headless의 임시 프로필로 40초 이내 PNG 변환하고 정확한 2배 픽셀 크기를 검사한다. 실패 시 SVG를 보존한다. `--demo`는 `docs/images/{jobs,thread,commits}-{light,dark}.png` 6장(jobs 93×37, thread 93×50, commits 93×24, 모두 UI 정리)을 만든다 |
| orch 훅 | 임시 `AGENT_SYNAPSE_HOME`과 `PATH`의 가짜 `codex`·`agy` 스텁으로 `orch _exec`·`fail`·`shot`을 직접 불러 이벤트 순서와 archive 파일을 확인. `jq` 없음·쓰기 실패에서도 orch 종료 코드가 같은지 확인 |
| 실데이터 | 실제 작업 1회 후 `synapse show last`와 `scripts/shot.sh`로 확인 |

README 데모 SVG는 둥근 모서리를 반지름 4.8의 사분원으로 잇고 각진 모서리는 유지한다. 점자 점 반지름은 1.7이며 22 높이 칸 중앙 16 높이에 4행을 균등 배치한다. 두 칸 글자의 기준선은 한 칸 글자보다 1 낮춘다. weather-app 커밋은 16개·4개 날짜로 구성하며 최신 로컬 2개, 작업 연결 12개, 가장 오래된 기록 전 2개로 작업 해시·근거와 일치시킨다.

## 12. 개발 단계

| 단계 | 내용 | 완료 조건 |
|---|---|---|
| 0 | 명세, 저장소, **틀**: 데모 데이터로 작업 목록·요약 패널·스레드·커밋, 7.3 가독성·7.4 스크롤, 밝은 테마, `--once`·`--screenshot`·`--demo`, 렌더·스크롤 테스트, `shot.sh`, CI, README | 93×37 밝은 테마 스크린샷 증거, 테스트 통과, 원격 첫 push |
| 1 | orch 기록 훅(git 상태 포함) + 훅 테스트, `journal`·`store`·`archive`, `synapse show`·`--json`, 실데이터로 목록·스레드 | 실제 orch 작업 뒤 `orch close`를 해도 지시·결과·로그·사진이 남고 화면과 `synapse show last`로 읽힌다 |
| 2 | codex 연결: 단계 항목, 토큰, 실행 중 따라 읽기 | 실행 중인 codex 워커의 명령이 1~2초 안에 화면에 보인다 |
| 3 | claude 연결: 사용자 요청·판단·`claude 확인`·보고, quota | 스레드가 사용자 요청부터 claude 보고까지 이어진다 |
| 4 | 커밋 화면과 `근거` 줄 (6.5) | 실행이 만든 커밋과 작업 밖 커밋이 구분된다 |
| 5 | 찾기(`/`), 원본 열기·경로 복사·스레드 복사·로그 보기(`o` `y` `Y` `l`), `import`, `prune`, `doctor` | 각 명령 테스트와 실데이터 확인 |
| 6 | agy 대화 추정 연결, 로그 안 찾기 | 실제 agy 워커 기록으로 확인 (아직 기록이 없다) |

- 틀을 먼저 만드는 이유: 좁은 밝은 창에서 읽히는지, 스크롤이 편한지를 데모 화면으로 먼저 확인하고 고정한다. 또 orch 훅은 열린 작업 탭이 하나도 없을 때만 넣을 수 있어(13절) 시점을 기다려야 한다.
- 각 단계가 끝나면 원격에 올린다(14절).

## 13. 정하지 않은 것

- orch 훅은 모든 프로젝트가 쓰는 `AI_DOC/bin/orch`를 바꾼다. 단계 1에서 `AI_DOC`에 별도 커밋으로 넣고, `AGENT_SYNAPSE=0`으로 끌 수 있게 한다.
  - 적용 시점: 모든 프로젝트에 열린 작업 탭(`.runs/.tab`)이 하나도 없을 때 적용한다. 작업 도중 orch가 바뀌면 그 작업은 시작 기록 없이 뒤 이벤트만 남을 수 있다.
  - 다른 세션이 그사이 orch를 고쳤으면, 그 변경이 커밋된 뒤 `orch/synapse-hook.patch`를 최신 orch에 다시 맞춰 적용한다.
- 보관 기간은 무기한으로 시작하고, 기록이 쌓인 뒤 `prune` 기본값을 정한다.

## 14. 저장소 운영 (형상관리)

| 항목 | 규칙 |
|---|---|
| 원격 | `origin` = `https://github.com/Damorisu/agent-synapse.git` |
| 담당 | 커밋·push·태그·GitHub 작업은 모두 codex `git` 역할이 한다. claude는 git을 쓰지 않는다 |
| 브랜치 | `main` 하나. 직선 이력(병합 커밋 없음). 실험은 로컬 브랜치에서 하고 정리해 `main`에 올린다 |
| 커밋 | 한 커밋에 한 가지 변경. `feat:` `fix:` `docs:` `test:` `ci:` `chore:` 접두사, 영어. AI 기여자 표기 없음 |
| push | 단계가 끝날 때, 또는 사용자가 요청할 때. push 전에 빌드·테스트 통과와 공개 점검을 한다 |
| 공개 점검 | 개인 절대 경로, 실제 세션 ID, 실제 프로젝트 이름, 실제 지시 본문, 이메일, 토큰·키가 커밋 내용에 없는지 확인한다. README·`docs/images/`는 `--demo` 화면만 |
| 기여자 | **사용자 한 명뿐.** 작성자·커미터는 모두 사용자 본인의 git 설정이다. `Co-authored-by` 등 공동 작성 표기, 봇 커밋, 자동 PR(Dependabot 등)을 두지 않는다. push 전에 전체 이력의 작성자·커미터·트레일러를 확인한다 |
| 태그 | 단계 1부터 단계 완료 커밋에 `v0.<단계>.0`. GitHub 릴리스는 사용자가 요청할 때만 만든다 |
| CI | GitHub Actions `ci.yml`: `ubuntu-latest`에서 `cargo build --release --locked`(경고는 오류), `cargo test --release --locked`. 읽기 권한만 쓰고 커밋하지 않는다. 외부 action은 `actions/checkout`만 쓴다. push 뒤 codex가 결과를 확인해 보고한다 |
| 무시 | `/target`, `.runs/`, `.shots/`, `.DS_Store`, `.claude/settings.local.json` |
