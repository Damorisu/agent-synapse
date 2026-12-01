# agent-synapse 명세

작성 2026-12-01 · 상태: 초안 v1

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

1. **기록은 orch가 쓰고 synapse는 읽기만 한다.** synapse가 꺼져 있어도 기록은 쌓인다. synapse가 죽어도 orch는 영향을 받지 않는다.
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
| `cmd_run`, 새 탭·분할 생성 호출 직전 | `run_start` | 잠금 안에서 시도 번호·실행 ID 기록, `in.md`·`.img` 복사. initial input으로 `_exec`가 즉시 시작되므로 창 생성 전에 준비한다 |
| `cmd_exec`, 워커 실행 직전 | `exec_begin` | 창의 pid |
| `cmd_exec`, 촬영까지 끝난 뒤 | `exec_end` | 종료 코드, 소요 초, `out.md`·`log` 복사, codex 세션 ID, 완료 사진 경로 |
| `cmd_fail`, `.fail` 생성 직후 | `run_fail` | 역할·실행 ID. 원래 종료 코드는 인자로 받지 않으므로 `exec_end`에서 얻는다 |
| `cmd_wait` 끝 | `wait_done` | 종료 코드, 30분 초과 여부, 역할별 결과 |
| `cmd_close`, 각 정상 반환 직전 | `job_close` | 삭제 전에 작업 ID·실패 파일 보존 여부를 보관한다. `.runs` 없음·전체 삭제의 조기 반환도 처리한다 |
| `cmd_shot`, `sips` 성공 후 경로 출력 전 | `shot` | 이름, 경로. archive의 `shots/`에 하드링크(실패 시 복사). 작업 밖 촬영이면 `job`은 null |
| `die`, 기존 stderr 출력·`exit 1` 전 | `error` | 하위 명령과 오류 문구. 기존 출력·종료 코드를 보존하고 훅 안에서는 `die`를 부르지 않는다 |

- 현재 orch에는 이 훅이 없다. `cmd_run`은 `run/close` 잠금 안에서 창을 만들고, `cmd_exec`는 별도 프로세스에서 실행된다. journal 잠금은 이 잠금과 분리한다.
- `cmd_wait`의 실행 역할 없음 조기 반환도 `wait_done`을 남긴다. 30분은 `wait` 호출부터의 대기 한도이며 워커 실행 제한이 아니다.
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
{"v":1,"ts":1764597708.394,"kind":"run_start","project":"/Users/me/projects/demo","job":"20261201-230148-a1f3","claude_session":"0c2a467a-…","run":"20261201-230148-a1f3.git.1","role":"git","agent":"codex","job_name":"v1.2.0 릴리스","attempt":1,"archive":"/Users/me/.agent-synapse/archive/demo~3f9c21/20261201-230148-a1f3","in_bytes":2137,"images":0}
{"v":1,"ts":1764597972.110,"kind":"exec_end","project":"/Users/me/projects/demo","job":"20261201-230148-a1f3","claude_session":null,"run":"20261201-230148-a1f3.git.1","rc":0,"secs":262,"out_bytes":812,"log_bytes":9292,"codex_session":"01a231e9-600e-79d0-b1e0-40fb6a384486","shot":"/Users/me/Pictures/agent-shots/demo/20261201/230612-git-done.png"}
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

**codex 세션에서 뽑는 것** (`event_msg` 중 `payload.type == "item_completed"`의 `item`. 2026-12 codex 0.160.1 실데이터로 확인):

| item.type | 스레드 항목 |
|---|---|
| `UserMessage` | 생략 (지시는 archive의 `in.md`를 쓴다) |
| `AgentMessage` | 워커 메시지 (`content[].text`) |
| `CommandExecution` | `$ 명령` + 종료 코드 + 소요 (`exit_code`, `duration`은 `{secs, nanos}` 객체). `command` 배열에서 `-lc` 또는 `-c` 다음 인자를 읽고, 없으면 전체 명령을 표시한다. 출력은 펼칠 때만 `aggregated_output` |
| `Reasoning` | `summary_text`가 있을 때만, 기본 접힘 |
| 파일 수정 전용 item (타입 미확인) | 2026-12 rollout 40개에서 관측되지 않음. `apply_patch` 호출도 없음. 셸을 통한 수정은 `CommandExecution`으로 기록되며 여기서 파일별 증감을 확정할 수 없다. 전용 item 실측 전에는 `✎ 파일 (+추가 −삭제)` 추출을 구현하지 않는다 |
| 그 밖 (`Extension` 등) | 개수만 센다 |

- `turn_context`에서 모델·effort, `token_count`의 `total_token_usage` 마지막 값에서 실행 토큰(입력·캐시·출력)을 얻는다.
- 현행 rollout에도 `response_item`이 함께 있다. `item_completed`와 중복 표시하지 않는다. 형식이 다른 세션은 `response_item`(`function_call`, `custom_tool_call`, `message`)로 대신 읽는다. 둘 다 없으면 "세션 형식을 읽지 못함"을 표시하고 나머지 화면은 그대로 보인다.
- 실행 중에는 rollout 파일을 증분으로 따라 읽어 마지막 단계를 실시간 표시한다.

**지휘 claude 세션에서 뽑는 것** (thinking 블록과 도구 입출력 본문은 쓰지 않는다):

- 사용자 요청: 작업의 첫 `run_start` 직전의 마지막 사용자 프롬프트(도구 결과가 아닌 user 메시지).
- claude 판단: 그 프롬프트부터 첫 `run_start`까지의 assistant 텍스트 블록. 같은 구간의 `quota` 이벤트도 함께 보인다.
- claude 보고: 작업의 마지막 `wait_done` 뒤부터 다음 사용자 프롬프트 전까지의 assistant 텍스트 블록.

**agy**: 결과는 `out.md`, 로그는 `log`(표준 오류)로 보인다. 대화 연결은 단계 5의 추정 연결이다. agy 폴더에는 쓰지 않으며 SQLite는 `immutable=1`로 연다(tokendex 규칙과 같음).

### 6.4 검색

- `/` 검색은 archive의 `*.in.md`, `*.out.md`와 작업명에서 대소문자 무시 부분 문자열로 찾는다. 로그는 `--logs`를 켤 때만 포함한다.
- 백그라운드 스레드에서 돌고, 결과가 오는 대로 목록에 붙는다.

## 7. 화면

### 7.1 공통

- 대상 크기: 60~220칸, 20~80줄. 어디서도 넘치거나 패닉하지 않는다. 60칸 미만이면 "창이 좁습니다" 한 줄만 그린다.
- 분할 창(80칸 안팎)이 기본 사용 환경이다. 좁으면 프로젝트 열 → 토큰 열 → 시간 열 순으로 뺀다.
- 색은 tokendex `theme.rs` 팔레트를 그대로 옮긴다: Claude 주황, Codex 파랑, agy 청록, 사용자·orch는 중립색. 참여자 색은 마커(`●`, `─▶`)에만 쓰고 글자는 중립색이다. 상태 색은 기호와 글자를 함께 쓴다(색각 이상 대비).
- 이모지는 쓰지 않는다(폭이 터미널마다 다르다). 기호: `● ─▶ ✓ ✗ ! ■ ? … ✎ $ ▣ ▸ ▾ ≈`.

### 7.2 실시간 (기본)

```
agent-synapse   실행 중 2 · 오늘 작업 5 · 실행 9 ✓7 ✗1          23:14:05  ?
──────────────────────────────────────────────────────────────────────────────
실행 중
 ● daily-gazette › v1.2.0 릴리스
   ⠋ git     codex  12:41  $ gh run list --branch main --limit 1       18.2k
 ● agent-synapse › 명세 검토
   ⠋ review  codex  01:03  ✎ docs/SPEC.md (+12 −4)                      6.1k
   ⠋ docs    agy    01:03  …
──────────────────────────────────────────────────────────────────────────────
최근
 23:06 daily-gazette  codex  ─▶ claude  git       ✓ 4m22s 31.5k  릴리스 생성
 23:01 daily-gazette  claude ─▶ codex   git       지시 2.1KB     # v1.2.0 릴리스
 22:40 tokendex       agy    ─▶ claude  research  ✗ rc 1  0:31
 22:39 tokendex       claude ─▶ agy     research  지시 0.8KB     요금표 확인
──────────────────────────────────────────────────────────────────────────────
 Enter 스레드  Tab 기록  p 프로젝트:전체  a 에이전트:전체  / 검색  q 종료
```

- 위: 실행 중인 실행을 작업별로 묶어 고정. 마지막 단계(명령·파일·메시지)를 한 줄로 갱신.
- 아래: 메시지 흐름. 최신이 아래, 새 항목이 오면 맨 아래로 따라간다(위로 이동하면 따라가기를 멈추고, `End`로 다시 켠다).

### 7.3 기록

```
기록   프로젝트:전체 · 기간:7일 · 상태:전체                               ?
──────────────────────────────────────────────────────────────────────────────
 시작         프로젝트       작업              실행           결과   시간   토큰
 12/01 23:01  daily-gazette  v1.2.0 릴리스     git·cx         ✓    4m22s  31.5k
 12/01 22:37  agent-synapse  명세 검토         review·cx      ✓    2m31s  12.0k
                                               docs·agy       ✓
 11/30 23:41  daily-gazette  UI 수정           ui·cx          ✗    0:52    8.1k
──────────────────────────────────────────────────────────────────────────────
 Enter 스레드  s 상태  ←→ 기간  p 프로젝트  a 에이전트  / 검색  Tab 실시간
```

### 7.4 스레드 (작업 상세)

```
daily-gazette › v1.2.0 릴리스          ✓ 1/1 · 4m22s · 31.5k · 20261201-230148
──────────────────────────────────────────────────────────────────────────────
23:00:12  사용자 ─▶ claude
          릴리스 만들어
23:01:02  claude   quota 5h 14% · 7d 10% → 단계 1
          형상관리는 codex에게 맡긴다
23:01:48  claude ─▶ codex · git                                    지시 2.1KB
          # v1.2.0 릴리스
          사용자가 "릴리스 만들어"라고 직접 요청했다. AGENTS.md 형상관리…
          ▸ 31줄 더
23:01:50  codex    시작 · gpt-6.1-sol · low · 세션 01a231e9
          $ gh run list --branch main --limit 1                    ✓ 0.8s
          $ gh release create v1.2.0 --target main …               ✓ 3.1s
23:06:12  codex ─▶ claude · git                     ✓ rc 0 · 4m22s · 31.5k
          릴리스 v1.2.0을 만들었다
23:06:13  ▣ 230612-git-done.png                                      o 열기
23:06:40  orch     close · 정리 완료
23:06:55  claude ─▶ 사용자
          v1.2.0 릴리스를 만들었습니다 …
──────────────────────────────────────────────────────────────────────────────
 ↑↓ 항목  Enter 펼치기  o 열기  y 경로 복사  l 로그  [ ] 이전·다음 작업  Esc
```

- 항목 단위로 선택한다. 긴 본문은 6줄까지 보이고 `Enter`로 펼친다.
- `l`은 선택한 실행의 로그 전체를 스크롤 화면으로 연다(5MB 넘으면 마지막 2,000줄).
- `o`: 사진·파일을 macOS `open`으로 연다. `y`: 경로를 `pbcopy`로 복사한다.
- 실행 중인 작업이면 새 단계가 오는 대로 붙는다.

### 7.5 키

| 키 | 범위 | 동작 |
|---|---|---|
| `q` / `Ctrl-C` | 전체 | 종료 |
| `Esc` | 전체 | 뒤로 (최상위면 종료) |
| `Tab` / `Shift-Tab` | 전체 | 실시간 ↔ 기록 |
| `?` | 전체 | 도움말 |
| `r` | 전체 | 다시 읽기 |
| `/` | 전체 | 검색 |
| `p` | 전체 | 프로젝트 필터 순환 (전체 → 현재 폴더 → 기록 있는 프로젝트들) |
| `a` | 전체 | 에이전트 필터 (전체 / codex / agy) |
| `F` | 전체 | 자동 따라가기: 새 작업이 시작되면 그 스레드를 연다 |
| `s` | 기록 | 상태 필터 (전체 / 실행 중 / 성공 / 실패) |
| `←` `→` | 기록 | 기간 (1 / 7 / 30 / 90일 / 전체) |
| `↑↓` `jk` `PgUp/PgDn` `g/G` | 목록·스레드 | 이동 |
| `Enter` | 목록 / 스레드 | 스레드 열기 / 항목 펼치기 |
| `o` `y` `l` `[` `]` | 스레드 | 7.4 참고 |

- 알림: 실행이 실패하거나 작업이 끝나면 상태 줄에 표시한다. `--notify`를 주면 OSC 9로 Ghostty 데스크톱 알림을 보낸다.

## 8. 명령

| 명령 | 동작 |
|---|---|
| `synapse` | 실시간 TUI |
| `synapse --here` | 현재 폴더 프로젝트만 |
| `synapse --follow` | 자동 따라가기를 켠 채 시작 (분할 창 상시 사용용) |
| `synapse --once [--view live\|history\|thread] [--job <ID>] [--size WxH]` | 한 화면을 텍스트로 출력하고 종료 |
| `synapse --screenshot <F.svg>` | 한 화면을 SVG로 저장 |
| `synapse --json` | 작업·실행 스냅샷 JSON |
| `synapse --demo` | 합성 데이터만 사용 |
| `synapse show [<작업ID>\|<실행ID>\|last]` | 스레드를 Markdown으로 출력 (`less`, 에이전트 확인용) |
| `synapse import [--dry-run]` | 과거 codex exec 세션과 프로젝트에 남은 실패 `.runs/`를 가져온다 |
| `synapse prune --older-than <N>d [--shots-only] [--dry-run]` | 오래된 archive 정리 |
| `synapse doctor` | orch 훅 설치, 저장 폴더 권한, 연결 가능한 로그 위치 점검 |

- 환경 변수: `AGENT_SYNAPSE_HOME`(저장 위치), `AGENT_SYNAPSE=0`(orch 기록 끄기).
- 에이전트는 실시간 TUI를 띄우지 않는다(종료할 수 없다). 화면 확인은 `--once`, `--screenshot`, 렌더 테스트로 한다.
- `synapse show last`는 claude가 워커의 결과를 `out.md`보다 자세히 확인할 때 쓸 수 있다.
- `import`는 `session_meta.originator == "codex_exec"`인 rollout을 실행으로 바꾼다. 역할은 알 수 없어 `?`, 지시는 첫 사용자 메시지에서 `# AGENTS.md instructions` 블록을 뺀 것, 결과는 마지막 `AgentMessage`. codex 세션 ID로 중복을 막고 화면에 `~`로 표시한다.

## 9. 코드 구조

Rust 2024, 바이너리 이름 `synapse`. 인자 처리는 직접 만든다.

| 파일 | 역할 |
|---|---|
| `src/main.rs` | 인자 처리, 하위 명령 |
| `src/model.rs` | `Event`, `Job`, `Run`, `RunState`, `Item`(스레드 항목), `Actor` |
| `src/journal.rs` | JSONL 증분 읽기 (offset·inode·크기, 보류 줄) |
| `src/store.rs` | 이벤트 → 작업·실행 상태 기계, 실행 중 판정, 필터 |
| `src/archive.rs` | archive 경로, 본문·로그 읽기, prune |
| `src/link/codex.rs` | rollout(`.zst` 포함) → 항목·토큰, 실시간 따라 읽기 |
| `src/link/claude.rs` | 지휘 세션 → 사용자 요청·claude 판단·보고 |
| `src/link/agy.rs` | 대화 db 추정 연결 (`immutable=1`) |
| `src/thread.rs` | 이벤트·archive·연결 결과를 시간순 스레드로 합친다 |
| `src/search.rs` | 백그라운드 검색 |
| `src/import.rs`, `src/doctor.rs` | 하위 명령 |
| `src/demo.rs` | 합성 데이터 |
| `src/fmt.rs` | 시간·크기·토큰 표기 |
| `src/tui/{mod,draw,theme,screenshot}.rs` | 화면. 테마·SVG 저장은 tokendex에서 옮긴다 |
| `scripts/shot.sh` | tokendex와 같은 증거 촬영 스크립트 |
| `orch/synapse-hook.patch` | orch 수정 원본. 적용은 `AI_DOC` 저장소에 한다 |

의존성 (그 밖은 직접 만든다):

| crate | 이유 |
|---|---|
| `ratatui` (crossterm) | 터미널 그리기·입력. 직접 만들기에는 크다 |
| `serde`, `serde_json` | JSONL과 rollout 파싱 |
| `chrono` | 로컬 시간대 변환·날짜 경계 |
| `zstd` | 압축된 codex rollout |
| `rusqlite` (bundled) | agy 대화 db (단계 5에서 추가) |
| `unicode-width` | 한글 폭 계산 |

쓰지 않는 것: `clap`(인자 직접 처리), `notify`(1초 폴링으로 충분), `regex`(부분 문자열 검색), `walkdir`·`dirs`(`std::fs`, `$HOME`).

## 10. 품질 기준

- 성능: 1년치 기록(작업 3,000, 실행 6,000)에서 시작 300ms 이하, 대기 중 CPU 1% 미만(release).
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
| 화면 | 모든 뷰 × 60x20, 80x30, 140x45, 220x60 렌더 테스트 (넘침·패닉 없음) |
| orch 훅 | 임시 `AGENT_SYNAPSE_HOME`과 `PATH`의 가짜 `codex`·`agy` 스텁으로 `orch _exec`·`fail`·`shot`을 직접 불러 이벤트 순서와 archive 파일을 확인. `jq` 없음·쓰기 실패에서도 orch 종료 코드가 같은지 확인 |
| 실데이터 | 실제 작업 1회 후 `synapse show last`와 `scripts/shot.sh`로 확인 |

## 12. 개발 단계

| 단계 | 내용 | 완료 조건 |
|---|---|---|
| 0 | 저장소, AGENTS.md, 이 명세 | 커밋 |
| 1 | orch 기록 훅 + 훅 테스트, `journal`·`store`·`archive`, `synapse show`·`--json` | 실제 orch 작업 뒤 `orch close`를 해도 지시·결과·로그·사진이 남고 `synapse show last`로 읽힌다 |
| 2 | TUI: 실시간·기록·스레드, 테마, `--once`·`--screenshot`·`--demo`, 렌더 테스트, `shot.sh` | 4개 크기 스크린샷 증거, 테스트 통과 |
| 3 | codex 연결: 단계 항목, 토큰, 실행 중 따라 읽기 | 실행 중인 codex 워커의 명령이 1~2초 안에 화면에 보인다 |
| 4 | claude 지휘 세션 연결: 사용자 요청·판단·보고, quota | 스레드가 사용자 요청부터 claude 보고까지 이어진다 |
| 5 | agy 추정 연결, 검색, `import`, `prune`, `doctor`, `--notify` | 각 명령 테스트와 실데이터 확인 |

단계 1을 먼저 하는 이유: 기록은 훅을 넣은 날부터 쌓인다. 화면은 쌓인 실데이터로 만들고 검증한다.

## 13. 정하지 않은 것

- orch 훅은 모든 프로젝트가 쓰는 `AI_DOC/bin/orch`를 바꾼다. 단계 1에서 `AI_DOC`에 별도 커밋으로 넣고, `AGENT_SYNAPSE=0`으로 끌 수 있게 한다.
  - 적용 시점: 모든 프로젝트에 열린 작업 탭(`.runs/.tab`)이 하나도 없을 때 적용한다. 작업 도중 orch가 바뀌면 그 작업은 시작 기록 없이 뒤 이벤트만 남을 수 있다.
  - 다른 세션이 그사이 orch를 고쳤으면, 그 변경이 커밋된 뒤 `orch/synapse-hook.patch`를 최신 orch에 다시 맞춰 적용한다.
- GitHub 공개 여부는 사용자가 정한다.
- 보관 기간은 무기한으로 시작하고, 기록이 쌓인 뒤 `prune` 기본값을 정한다.
