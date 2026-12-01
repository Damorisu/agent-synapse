# agent-synapse

claude가 `orch`로 codex·agy에게 일을 맡기고 결과를 받는 과정을 **실시간으로 보여 주고 기록을 찾아볼 수 있게** 하는 Rust 터미널 화면.
설계는 `docs/SPEC.md`가 기준이다. 명세와 다르게 만들 때는 명세를 먼저 고친다.

## 명령 (단계 1 이후)

| 할 일 | 명령 |
|---|---|
| 빌드 | `cargo build --release` (경고 0개 유지) |
| 테스트 | `cargo test --release` |
| 화면 확인 | `COLUMNS=80 LINES=30 ./target/release/synapse --once` |
| 스레드 확인 | `./target/release/synapse show last` |
| JSON | `./target/release/synapse --json` |

- 에이전트는 실시간 TUI를 띄우지 않는다(종료할 수 없다). 화면은 `--once`, `--screenshot`, 렌더 테스트로 확인한다.

## 규칙

- **다른 도구의 폴더(`~/.claude`, `~/.codex`, `~/.gemini`)에는 아무것도 쓰지 않는다.** agy SQLite는 `immutable=1` URI로 연다.
- 인증 파일(`oauth_creds.json`, `auth.json`, `.credentials.json` 등)은 읽지 않는다.
- claude의 thinking 블록과 도구 입출력 본문은 화면에 보이지 않는다(명세 6.3).
- orch 훅의 실패는 orch의 종료 코드·출력을 바꾸지 않는다. 훅 수정은 `orch/synapse-hook.patch`에 두고, 적용은 `AI_DOC` 저장소에 별도 커밋한다.
- 색은 tokendex `src/tui/theme.rs` 팔레트를 옮겨 쓴다. 참여자 색은 마커에만, 글자는 중립색. 상태는 기호와 글자를 함께 쓴다. 이모지는 쓰지 않는다.
- 화면은 60~220칸 어디서도 넘치거나 패닉하지 않아야 한다. 렌더 테스트가 여러 크기를 검사한다.
- 외부 crate는 명세 9절 표에 있는 것만 쓴다. 새로 넣으려면 직접 만들기 어려운 이유를 명세에 적는다.
- 테스트 fixture는 합성 데이터로 만든다. 실제 로그·지시 본문을 저장소에 넣지 않는다.

## 스크린샷 증거 (필수)

- 화면에 영향을 주는 변경은 스크린샷으로 증거를 남긴다: `scripts/shot.sh <label>` → `.shots/<label>-80x30.{svg,png}`, `.shots/<label>-140x45.{svg,png}`. `.shots/`는 커밋하지 않는다.
- README용 이미지는 `scripts/shot.sh --demo <label>`로 만든 `--demo` 화면만 `docs/images/`에 커밋한다. 실데이터(프로젝트 이름, 지시 본문, 세션 ID)가 보이는 화면은 공개하지 않는다.
- 워커의 `.runs/<역할>.out.md`, claude의 보고, 작업 기록에 스크린샷 경로를 적는다. 비교할 때는 label에 `before-`/`after-`를 붙인다.

## 작업 방식

- 공통 워크플로(`~/.claude/skills/workflow`)를 따른다: `orch quota` 단계에 따라 조사는 agy, 실행·검토는 codex에게 넘긴다.
- **형상관리(커밋, 히스토리, push, GitHub)는 모두 codex가 한다.** claude는 git을 직접 하지 않는다.
- 커밋 메시지는 `feat:` / `fix:` / `docs:` / `test:` 접두사를 쓰고 영어로 쓴다. **`Co-Authored-By` 같은 AI 기여자 표기를 넣지 않는다.**
- README에는 프로젝트 설명만 넣는다.
- **코드에 주석을 쓰지 않는다.** 의도는 이름과 테스트로 드러낸다. 셸 스크립트도 같다.
- **작업 기록은 이 파일의 「작업 기록」에 최신순으로 남긴다.** 날짜, 한 일, 결정, 남은 문제를 적는다.

## 작업 기록

### 2026-12-01 orch 훅 적용 시점 검토 및 커밋
- `cb51f54` 이후 명세 6.2·13과 작업 기록을 대조했다. 적용 중인 작업에 끝 기록이 반드시 남는다는 단정을 뒤 이벤트만 남을 수 있다는 설명으로 고쳤다.
- 결정: 열린 작업 탭이 없을 때 훅 적용, 시작 이벤트가 없는 작업의 `기록 일부` 표시를 지정한 문서 커밋에 반영한다. 원격·push는 하지 않는다. 화면 변경이 없어 스크린샷은 해당 없음.
- 남은 문제: 이번 변경에서 추가로 판단할 사항 없음.

### 2026-12-01 실행 ID·겹침 결정 검토 및 커밋
- `fc868f0` 이후 명세 5.2·6.2와 작업 기록의 변경을 대조했다. `.rid`는 채택하지 않은 방식의 설명으로만 남아 있으며 명백한 모순은 없었다.
- 결정: `_exec` 인자로 실행 ID 전달, 같은 역할 동시 실행의 `겹침` 표시를 지정한 문서 커밋에 반영한다. 원격·push는 하지 않는다. 화면 변경이 없어 스크린샷은 해당 없음.
- 남은 문제: 이번 변경에서 추가로 판단할 사항 없음.

### 2026-12-01 명세 검토 및 저장소 시작
- 실제 `AI_DOC/bin/orch` 흐름과 12월 rollout 40개를 읽기 전용으로 대조했다. 실행 ID 사전 준비, journal 잠금, 훅 출력 격리, close 조기 반환·삭제 전 정보 보존, wait 시간 기준을 고쳤다.
- Codex `duration` 객체와 명령 인자 처리, 현행 `response_item` 중복을 명시했다. 파일 수정 전용 타입은 관측 근거가 없어 미확인으로 정정했다.
- 결정: 지정한 네 파일을 main의 초기 커밋에 포함하고 원격·push는 하지 않는다. 화면 변경이 없어 스크린샷은 해당 없음.
- 결정(claude): 실행 ID는 `.rid` 파일 대신 `_exec` 명령줄 인자로 넘긴다. 같은 역할 동시 실행은 orch를 바꾸지 않고 synapse가 `겹침`으로 표시한다(명세 5.2, 6.2).
- 결정(claude): orch 훅은 열린 작업 탭이 하나도 없을 때 적용하고, 훅 적용 전에 시작된 작업은 `기록 일부`로 보여 준다(명세 6.2, 13). 확인 당시 daily-gazette의 codex 워커가 orch로 실행 중이었고, orch 파일은 11-30 이후 바뀌지 않았다.
- 남은 문제: 파일 수정 전용 item이 있는 rollout 표본과 agy 대화의 정확한 연결 방법.

### 2026-12-01 명세 작성 (단계 0)
- `docs/SPEC.md` 초안 v1 작성. 목적, 기록 계층(orch 훅), 이벤트 형식, 저장 구조, 연결 방법, 화면 3개(실시간·기록·스레드), 명령, 코드 구조, 품질 기준, 개발 단계 1~5.
- 결정: 기록은 orch가 `jq`로 `~/.agent-synapse/journal/*.jsonl`에 쓰고 본문은 archive로 복사한다. synapse는 읽기 전용. `.runs/` 감시와 codex 로그 역추적은 기록 누락·정보 부족으로 주 방식에서 뺐다.
- 확인한 사실: codex 0.160.1 워커 로그에 `session id: <uuid>` 줄이 있다. orch를 부른 셸에 `CLAUDE_CODE_SESSION_ID`가 있다. codex rollout의 `event_msg`/`item_completed`에 `AgentMessage`, `CommandExecution`(command, exit_code, duration), `Reasoning` 항목이 있다.
- 남은 문제: agy 워커 대화의 정확한 연결 방법(현재는 프로젝트·시간 추정), 파일 수정 전용 item.type·필드는 2026-12 rollout 40개에서 관측되지 않았고 `apply_patch` 호출도 없어 미확인이다. 셸 수정은 `CommandExecution`으로 남는다. 전용 item이 있는 표본이 필요하다.
