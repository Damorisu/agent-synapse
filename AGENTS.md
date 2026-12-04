# agent-synapse

claude가 `orch`로 codex·agy에게 일을 맡기고 결과를 받는 과정을 **실시간으로 보여 주고 기록을 찾아볼 수 있게** 하는 Rust 터미널 화면.
설계는 `docs/SPEC.md`가 기준이다. 명세와 다르게 만들 때는 명세를 먼저 고친다.

## 명령

| 할 일 | 명령 |
|---|---|
| 빌드 | `cargo build --release` (경고 0개 유지) |
| 테스트 | `cargo test --release` |
| 화면 확인 (실제 자리 93×37) | `./target/release/synapse --demo --once --size 93x37 [--view jobs\|thread\|commits] [--job "UI 정리"]` |
| 스레드 확인 | `./target/release/synapse show [--demo] [last\|작업ID\|작업명]` |
| JSON | `./target/release/synapse --json` |
| 작업 배치 열기 | 새 Ghostty 탭에서 `work` (`scripts/work`, 사람이 입력하는 명령) |
| orch 기록 시험 | `orch/test-hook.sh <고친 orch> [원래 orch]` (macOS 전용, 가짜 codex·Ghostty로 run→_exec→wait→close) |

- 에이전트는 실시간 TUI를 띄우지 않는다(종료할 수 없다). 화면은 `--once`, `--screenshot`, 렌더 테스트로 확인한다.

## 규칙

- **다른 도구의 폴더(`~/.claude`, `~/.codex`, `~/.gemini`)에는 아무것도 쓰지 않는다.** agy SQLite는 `immutable=1` URI로 연다.
- 인증 파일(`oauth_creds.json`, `auth.json`, `.credentials.json` 등)은 읽지 않는다.
- claude의 thinking 블록과 도구 입출력 본문은 화면에 보이지 않는다(명세 6.3).
- orch 훅의 실패는 orch의 종료 코드·출력을 바꾸지 않는다. 훅을 바꿀 때는 `orch/synapse-hook.patch`를 다시 만들고 `orch/test-hook.sh`를 통과시킨 뒤, 열린 작업 탭(`.runs/.tab`)이 하나도 없을 때 `AI_DOC/bin/orch`에 적용하고 `AI_DOC`에 별도 커밋한다.
- 실데이터 기록은 `~/.agent-synapse/`(또는 `AGENT_SYNAPSE_HOME`)에 있다. 저장소에 넣지 않는다.
- 색은 tokendex `src/tui/theme.rs` 팔레트를 옮겨 쓴다. 참여자 색은 마커에만, 글자는 중립색. 상태는 기호와 글자를 함께 쓴다. 이모지는 쓰지 않는다.
- 화면의 기준 자리는 작업 탭(왼쪽 claude, 오른쪽 위 tokendex) 오른쪽 아래 **93칸 × 37줄**(위에 tokendex 93×17)이고 밝은 테마다(명세 7.1). 60~220칸 어디서도 넘치거나 패닉하지 않아야 하며 렌더 테스트가 여러 크기를 검사한다.
- 외부 crate는 명세 9절 표에 있는 것만 쓴다. 새로 넣으려면 직접 만들기 어려운 이유를 명세에 적는다.
- 테스트 fixture는 합성 데이터로 만든다. 실제 로그·지시 본문을 저장소에 넣지 않는다.

## 스크린샷 증거 (필수)

- 화면에 영향을 주는 변경은 스크린샷으로 증거를 남긴다: `scripts/shot.sh <label>` → `.shots/<label>-<화면>-<크기>[-dark].{svg,png}` (93x37 밝음·어두움, 83x55). `.shots/`는 커밋하지 않는다.
- README용 이미지는 `scripts/shot.sh --demo <label>`로 만든 `--demo` 화면만 `docs/images/`에 커밋한다(`{jobs,thread,commits}-{light,dark}.png` 6장, jobs 93x37, thread 93x50, commits 93x24, 모두 `UI 정리`). Chrome headless의 임시 프로필로 40초 이내 변환하며 PNG 크기는 SVG의 2배여야 한다. 실패하면 SVG를 보존한다. 실데이터(프로젝트 이름, 지시 본문, 세션 ID)가 보이는 화면은 공개하지 않는다.
- 워커의 `.runs/<역할>.out.md`, claude의 보고, 작업 기록에 스크린샷 경로를 적는다. 비교할 때는 label에 `before-`/`after-`를 붙인다.

## 작업 방식

- 공통 워크플로(`~/.claude/skills/workflow`)를 따른다: `orch quota` 단계에 따라 조사는 agy, 실행·검토는 codex에게 넘긴다.
- **형상관리(커밋, 히스토리, push, GitHub)는 모두 codex가 한다.** claude는 git을 직접 하지 않는다.
- 커밋 메시지는 `feat:` / `fix:` / `docs:` / `test:` / `ci:` / `chore:` 접두사를 쓰고 영어로 쓴다. **`Co-Authored-By` 같은 AI 기여자 표기를 넣지 않는다.**
- **저장소 기여자는 사용자 한 명뿐이다.** 모든 커밋의 작성자·커미터는 사용자 본인의 git 설정(`user.name`·`user.email`)이다. 다른 이름·봇 계정으로 커밋하지 않고, 커밋하는 GitHub Actions·Dependabot·자동 PR을 두지 않는다. push 전에 `git log --format='%an %ae | %cn %ce | %(trailers)'`로 확인한다.
- README에는 프로젝트 설명만 넣는다.
- **코드에 주석을 쓰지 않는다.** 의도는 이름과 테스트로 드러낸다. 셸 스크립트도 같다.
- **작업 기록은 이 파일의 「작업 기록」에 최신순으로 남긴다.** 날짜, 한 일, 결정, 남은 문제를 적는다.

## 작업 기록

### 2026-12-04 `work`가 tokendex를 항상 옵션 없이 켬
- 사용자 보고: `work`로 연 탭의 tokendex가 `--no-agy-quota`로 켜져 agy 남은 양이 보이지 않았다. 원인은 이미 켜진 tokendex가 있으면 중복 `agy /usage` 조회를 피하려고 이 옵션을 붙이던 분기였다.
- 결정: tokendex가 조회 결과를 사용자 캐시 폴더에 공유하고 잠금으로 한 번만 조회하게 바뀌었으므로(tokendex 같은 날 작업 기록) `scripts/work`의 `pgrep` 분기를 지우고 항상 `tokendex`로 켠다. 명세 7.1도 맞췄다.
- 검증: `sh -n scripts/work`. 사용자 지시로 `work`는 실행하지 않았다.
- 검토(codex): 남은 변수·인자 불일치나 명세와의 차이는 없으며 osascript 인자 4개와 AppleScript 수신 4개가 일치한다. `sh -n scripts/work`·`git diff --check` 통과, 슬롭 미검증(agy 두 번 실패).
- 남은 문제: 없음.

### 2026-12-03 `work` 명령 검토 · 커밋 · push
- 작업 트리의 `scripts/work`, 명세 7.1, 명령 표·작업 기록을 검토했다. 명백한 오류는 발견하지 못했다.
- 검증: `sh -n scripts/work`, `git diff --check` 통과. 사용자 지시로 `scripts/work`는 실행하지 않았다. Rust 코드는 바뀌지 않았다.
- 결정: 세 파일을 지정한 feat 커밋에 넣고 `scripts/work`는 100755로 보존한다. 사용자 git 설정의 작성자·커미터와 빈 트레일러를 확인한 뒤 main을 일반 push한다. 태그·릴리스는 만들지 않는다.
- 스크린샷: 앞선 작업 기록의 실데이터 사진을 유지하며 커밋하지 않는다.
- 남은 문제: push·CI 결과는 최종 보고에 남긴다.

### 2026-12-03 `work` 명령: 작업 배치 열기
- `scripts/work`를 만들고 `~/.local/bin/work`로 링크했다. 새 탭에서 입력하면 왼쪽 셸, 오른쪽 위 tokendex, 오른쪽 아래 synapse로 나뉜다(명세 7.1).
- 결정: 사용자 지시("입력하면")로 자동 실행은 넣지 않았다. `~/.zshrc`, Ghostty 설정, orch는 바꾸지 않았다. 이미 나뉜 탭에서는 거부한다.
- 검증: 시험 탭에서 실행해 왼쪽 121×55, tokendex 93×17, synapse 93×38, 초점 왼쪽을 쟀다. 시험 탭을 닫은 뒤 남은 프로세스는 없다. 거부 5가지(터미널 아님, Ghostty 아님, 인자 있음, 이미 나뉜 탭, 작은 탭)를 확인했다. 나뉜 탭과 작은 탭은 `tty`·`stty`를 가짜로 바꿔 확인했다.
- 스크린샷: `~/Pictures/agent-shots/agent-synapse/20261203/163618-work-layout.png`(실데이터, 커밋하지 않음).
- 남은 문제: 없음.

### 2026-12-02 README 이미지 검토 · 커밋 · push
- claude가 Chrome으로 만든 `docs/images/{jobs,thread,commits}-{light,dark}.png` 6장을 직접 열어 모서리·한글·제목 색·커밋 예시·스레드 전체 표시를 확인했다.
- README의 picture 경로 6개가 실제 파일과 일치하며 옛 크기 포함 이미지 참조는 없다. PNG 6장을 합성 데모와 대조했고 실제 프로젝트·세션 정보는 없다. 이미지는 다시 만들지 않았다.
- 검증: 첫 커밋 단독 release 테스트 45개와 전체 변경의 `RUSTFLAGS="-D warnings" cargo test --release` 50개, `bash -n scripts/shot.sh`, diff 공백 검사를 통과했다.
- 결정: 제목·실행명 수정, 재현 가능한 스크린샷, README 이미지·문서 순서로 사용자 git 설정의 작성자·커미터로 세 커밋을 만들고 일반 push한다. 태그는 만들지 않는다.
- 남은 문제: push·CI·이미지 URL 확인 결과는 최종 보고에 남긴다.

### 2026-12-02 README 이미지 2차 손질 구현
- SVG 둥근 모서리를 반지름 4.8 사분원으로 연결하고 점자 반지름 1.7·중앙 16 높이 배치, 두 칸 글자 기준선 +1을 적용했다. 각진 모서리는 유지한다.
- weather-app 합성 커밋 16개를 4개 날짜로 구성했다. 최신 로컬 2개·작업 연결 12개·가장 오래된 기록 전 2개이며 작업·실행 해시와 결과 근거를 맞췄다. README demo thread 촬영은 93×50으로 바꿨다.
- 검증: 경고를 오류로 처리한 release 테스트 50개, clippy 전체 대상 경고 0, release 빌드·셸 문법·diff 공백 검사 통과. commits 93×24는 4개 날짜·16개 커밋이 한 화면에 보이며 thread 93×50은 근거·사진·확인·보고까지 보인다.
- 결정: 사용자 지시로 PNG 생성·Chrome 실행·커밋은 하지 않았다. 스크린샷 증거 경로는 없으며 기존 이미지 변경분은 그대로 유지했다.
- 남은 문제: PNG에서 모서리·점자·한글 정렬의 시각 확인은 수행하지 않았다.

### 2026-12-02 README 이미지 품질 개선 구현
- SVG 여백·둥근 배경·칸별 글자 배치·벡터 선·대비 보정, 제목 Reset 색과 실행 단위 요약을 구현했다. 데모 촬영 시각을 고정하고 weather-app 커밋 표본을 늘렸다.
- Chrome headless 임시 프로필 변환·40초 제한·2배 크기 검사와 테마별 README picture 및 문서를 맞췄다.
- 결정: 사용자 지시로 Chrome 실행·PNG 생성·기존 PNG 삭제·커밋은 하지 않는다. 구형 PNG는 데모 촬영 성공 후 스크립트가 삭제한다.
- 검증: 경고를 오류로 처리한 release 테스트 49개, clippy 전체 대상 경고 0, 셸 문법·diff 공백 검사 통과.
- 남은 문제: 실제 Chrome 변환과 밝음·어두움 PNG 시각 확인은 claude·git 역할이 수행한다. 스크린샷 증거는 이번 구현에서 생성하지 않았다.

### 2026-12-02 단계 5 검토 · 커밋 · push · 태그 준비
- add398a 이후를 검토했다. import 세션 ID의 경로 이탈을 막고 기록 하위 폴더의 심볼릭 링크를 거부하며 본문을 0600 임시 파일로 교체한다. 본문 쓰기 실패는 오류로 끝낸다. prune은 심볼릭 링크인 archive·프로젝트·작업·사진 폴더를 건너뛰고 날짜 계산 오버플로를 막았다.
- 빈 스레드의 로그 키 패닉과 doctor가 파일 이름순으로 마지막 이벤트를 고르던 오류를 고쳤다. 명세의 y 키를 원본 경로 복사로 정정하고 prune 파일명·agy 의존성 단계를 맞췄다.
- 검증: 경고를 오류로 처리한 release 테스트 43개, release 빌드와 diff 공백 검사 통과. 실데이터는 읽기만 했다: import dry-run 169개 후보·실제 기록 7개 제외, prune 30일 dry-run 0개, doctor 문제 없음. import·prune 쓰기는 실행하지 않았다.
- 스크린샷: `.shots/after-stage5-review-{jobs,thread,commits}-93x37.{svg,png}`, `.shots/after-stage5-review-jobs-93x37-dark.{svg,png}`, `.shots/after-stage5-review-jobs-83x55.{svg,png}`. 기본 PNG 변환 실패 후 글꼴 지정으로 변환하고 thread를 확인했다. 실데이터 이미지는 커밋하지 않는다.
- 결정: 사용자 설정 작성자·커미터로 지정한 세 커밋을 만들고 일반 push한다. demo 모델 초기화는 첫 커밋에 포함해 빌드를 유지한다. CI 통과 시 마지막 커밋에 주석 태그 v0.5.0을 push하며 릴리스는 만들지 않는다.
- 남은 문제: push·CI·태그 결과는 최종 보고에 남긴다. 추가 판단 사항 없음.

### 2026-12-02 단계 5 마무리: import·prune·성능
- `synapse import [--dry-run]`: 과거 codex exec 세션(`.zst` 포함) 168개를 가져왔다(실제 기록과 겹치는 7개는 건너뜀). `journal/import.jsonl`·`archive/imported/<세션>/`에 0600/0700으로 쓰고, 다시 실행하면 새로 만든다. 화면 표시 `~ … (가져옴)`. 세션 메타의 계정 정보는 읽지 않는다.
- `synapse prune --older-than <N>d [--shots-only] [--dry-run]`: archive 작업 폴더를 이름의 날짜로 골라 지운다. journal은 지우지 않는다.
- 성능: 가져온 뒤 시작이 0.75초였다. 원인은 codex 세션을 하나씩 읽는 것(→ 캐시에 없는 것을 스레드로 미리 읽음)과 매 갱신마다 모든 프로젝트에 git을 부르는 것(→ 커밋 화면에서 보는 프로젝트 하나만 필요할 때 읽음)이었다. `--json` 0.13초, 커밋 화면 0.22초로 줄었다.
- 결정: agy 대화 추정 연결과 로그 안 찾기는 단계 6으로 옮겼다. 실제 agy 워커 기록이 아직 없어 검증할 수 없다.
- 검증: 테스트 43개(import·prune 포함), 경고 0, clippy 0.

### 2026-12-02 단계 5 앞부분: 원본 열기·복사·로그·찾기·doctor
- 스레드 항목마다 원본 경로(`Item.source`)를 둔다: 지시·결과는 archive의 `in.md`·`out.md`, 워커 작업은 codex rollout(없으면 로그), 사진은 사진 파일, 요청·판단·확인·보고는 claude 세션 파일. 워커 작업은 로그 경로(`Item.log`)도 둔다. `synapse show`에 `원본:` 줄로 보인다.
- 키: `o` 원본 열기(`open`, 글 파일은 `open -t`), `y` 경로 복사, `Y` 스레드 Markdown 복사(`pbcopy`), `l` 로그 보기(줄 번호, 마지막 2,000줄, `F` 끝 따라가기, 휠), `/` 찾기(작업명·본문·워커 단계, 목록 필터, 스레드는 처음 맞는 항목으로, `Esc` 해제). 도움말과 키 줄을 고쳤다.
- `synapse doctor`: orch 훅·jq·기록 폴더 권한·이벤트 수·마지막 이벤트·archive 크기·codex·claude 세션 위치 점검. 이 컴퓨터에서 문제 없음.
- 검증: 테스트 41개(찾기 필터·해제·처음 맞는 항목, 로그 보기 줄 번호·이동·돌아가기 포함), 경고 0, clippy 0.
- 남은 문제: 단계 5 나머지(`import`, `prune`, agy 대화 추정 연결, 로그 안 찾기). `o`·`y`는 macOS `open`·`pbcopy`에 기대므로 테스트하지 않는다.

### 2026-12-02 단계 4 검토 · 커밋 · push · 태그 준비
- 단계 4 변경과 명세 6.5를 검토했다. 원격 최근 1,000개만 검사하던 올림 판정을 도달 가능한 전체 이력으로 고쳤고, 첫 기록 전 60초도 작업 밖으로 취급하던 경계를 없앴다. 원격 유무·올림·로컬 커밋과 첫 기록 직전 커밋 회귀 검사를 보강했다.
- 검증: `RUSTFLAGS="-D warnings" cargo test --release` 39개, release 빌드 경고 0, `git diff --check` 통과. 실데이터 22개 중 기록 이후 9개가 journal 실행 전후 head와 작업 표시에 일치하고 나머지 13개는 기록 전이다. Git 호출은 읽기 명령이며 `GIT_OPTIONAL_LOCKS=0`을 쓴다.
- 스크린샷: `.shots/after-stage4-review-{jobs,thread,commits}-93x37.{svg,png}`, `.shots/after-stage4-review-jobs-93x37-dark.{svg,png}`, `.shots/after-stage4-review-jobs-83x55.{svg,png}`. 기본 PNG 변환 실패 뒤 글꼴을 지정해 변환하고 commits와 README 데모 이미지를 확인했다. 실데이터 사진은 커밋하지 않는다.
- 결정: 사용자 git 설정으로 지정한 코드·문서 두 커밋을 일반 push하고 CI 통과 시 마지막 커밋에 주석 태그 `v0.4.0`을 올린다. 기존 원격 시작 커밋의 GitHub 커미터는 앞선 기록대로 유지한다.
- 남은 문제: push·CI·태그 결과는 최종 보고에 남긴다. 추가 판단 사항 없음.

### 2026-12-02 단계 4: 커밋 화면 실데이터
- `src/link/git.rs`: 저장소 상태(브랜치, `@{u}`, 올릴·받을 수, 바뀐 파일 수)와 최근 커밋 200개(증감 `--numstat`), 원격에 올라간 커밋 집합을 읽는다(10초 캐시, `GIT_OPTIONAL_LOCKS=0`).
- `src/store.rs`: 실행마다 만든 커밋을 `Run.commits`에 담고, 커밋 화면의 각 커밋에 `에이전트·역할 › 작업`·`작업 밖`·`기록 전`을 붙인다. 원격이 없으면 `원격 없음`·`—`.
- 화면: 커밋 제목 열 뒤 한 칸 띄움, 증감 열 13칸.
- 검증: 테스트 39개(임시 git 저장소로 실행 커밋·작업 밖·기록 전 구분 포함), 경고 0, clippy 0. 실데이터 agent-synapse에서 기록 시작 뒤 커밋 9개가 모두 해당 작업에 붙고 그 전 커밋은 `기록 전`으로 보였다. 증거 `.shots/stage4-real-*`(커밋하지 않음).
- 남은 문제: 단계 5(agy 대화 추정 연결, 찾기, `import`, `prune`, `doctor`, 원본 열기·복사·로그 보기 키).

### 2026-12-02 단계 3 검토 · 커밋 · push · 태그 준비
- `5264884` 이후 단계 3 변경을 검토했다. 첫 실행 경계를 job_open 대신 실제 run_start로 고쳐 그 사이의 요청·판단 누락을 막았다. 같은 메시지의 앞 80자가 같은 블록이 사라지는 중복 판정과 도구 입력 2000자 뒤 확인 경로 누락도 고쳤다. thinking과 도구 입출력 본문은 Claude 화면 항목에 넣지 않는다.
- 검증: `RUSTFLAGS="-D warnings" cargo test --release` 36개, clippy 경고 0, `git diff --check` 통과. 실데이터 `단계 2 커밋`의 요청("이어서 작업해라"), 19:37 out.md 열람, 19:38~19:39 보고 두 문장을 원본 지휘 세션과 대조했다.
- 스크린샷: `.shots/after-stage3-review-{jobs,thread,commits}-93x37.{svg,png}`, `.shots/after-stage3-review-jobs-93x37-dark.{svg,png}`, `.shots/after-stage3-review-jobs-83x55.{svg,png}`. 기본 PNG 변환 실패 뒤 글꼴을 지정해 변환하고 thread를 확인했다. 실데이터 이미지는 커밋하지 않는다.
- 결정: 사용자 git 설정의 작성자·커미터로 지정한 코드·문서 두 커밋을 만들고 일반 push한다. CI 통과 시 마지막 커밋에 주석 태그 `v0.3.0`을 만들어 push하며 릴리스는 만들지 않는다. 별도로 준비된 단계 4 `src/link/git.rs`는 포함하지 않는다.
- 남은 문제: push·CI·태그 결과는 최종 보고에 남긴다. 추가 판단 사항 없음.

### 2026-12-02 단계 3: claude 세션 연결
- `src/link/claude.rs`: 지휘 세션(`~/.claude/projects/*/<id>.jsonl`)을 증분으로 읽어 사용자 말(`origin.kind == "human"`, 도중에 보낸 `queued_command`), assistant 텍스트, 도구 호출을 뽑는다. thinking은 읽지 않는다. 작업마다 요청·판단·확인(`out.md 읽음`, `사진 N장 봄`)·보고 구간을 계산한다.
- `src/store.rs`: 스레드에 요청·판단(quota와 합침)·확인·보고 항목을 넣고 흐름 요약을 채운다. 보고 구간은 작업 끝부터 다음 턴 또는 같은 세션의 다음 작업 전까지다. 상대 경로 `.runs/<역할>.out.md`는 세션의 작업 폴더 프로젝트이거나 입력에 프로젝트 경로가 있을 때만 확인으로 인정한다.
- `synapse show`: 본문 제목을 두 단계 낮춰 항목 제목과 섞이지 않게 했다.
- 검증: 테스트 35개(경고 0, clippy 0). 실데이터에서 `단계 2 커밋` 작업이 사용자 요청("이어서 작업해라") → 판단 → 지시 → 작업(명령 30, 실패 1) → 결과 → 사진 → 확인(out.md 읽음) → 정리 → 보고로 이어졌고, 동시에 돌던 AI_DOC 작업도 절대 경로로 확인이 잡혔다. 증거 `.shots/stage3-real-*`(커밋하지 않음).
- 남은 문제: 커밋 화면 실데이터(단계 4), agy 대화 연결·찾기·import·prune·doctor(단계 5).

### 2026-12-02 단계 2 검토 · 커밋 · push · 태그 준비
- `5780e61` 이후 전체 변경을 검토했다. commentary 외 메시지·명령이 아닌 도구 입력의 단계 노출, 긴 로그에서 세션 ID 누락, sleep 복합 명령의 실패 누락, 같은 초의 세션 캐시 갱신, diff 본문의 `+++`·`---` 집계를 고쳤다. 유니코드 조합 문자 자르기의 폭 초과도 고쳤다.
- 검증: `RUSTFLAGS="-D warnings" cargo test --release` 33개, clippy 경고 0, `git diff --check` 통과. 실데이터 `CI 수정·태그`의 명령 11개를 해당 rollout과 원문·순서까지 대조했고 실패 0·커밋 2가 일치했다. 실데이터 작업 5개의 스레드를 60·83·93·220칸에서 렌더했다.
- 스크린샷: `.shots/after-stage2-review-{jobs,thread,commits}-93x37.{svg,png}`, `.shots/after-stage2-review-jobs-93x37-dark.{svg,png}`, `.shots/after-stage2-review-jobs-83x55.{svg,png}`. 기본 PNG 변환 실패 뒤 글꼴을 지정해 변환하고 jobs·thread를 확인했다. 실데이터 이미지는 커밋하지 않는다. 처음 thread 촬영에서 패닉이 한 번 있었고, 수정 후 재촬영과 전체 실데이터 렌더에서 재발하지 않았다.
- 결정: 사용자 git 설정의 작성자·커미터로 코드·문서 두 커밋을 만들고 강제 옵션 없이 push한다. CI가 통과하면 마지막 커밋에 주석 태그 `v0.2.0`을 만들어 push한다. 릴리스는 만들지 않는다.
- 남은 문제: push·CI·태그 결과는 최종 보고에 남긴다.

### 2026-12-02 단계 2: codex 세션 연결
- `src/link/codex.rs`: rollout(`.jsonl`·`.jsonl.zst`)에서 명령(종료 코드·소요), 워커 메시지(`commentary`만), 파일 수정(`FileChange` diff 증감), 사진 열람(`ImageView`), 대기 묶음(`clock.sleep`·`sleep`), 웹 검색·MCP 도구, 모델·effort, 토큰, 실행 중인 명령을 뽑는다. 세션은 `exec_end.codex_session` 또는 실행 중 로그의 `session id:`로 찾는다.
- 화면: 단계 종류별 기호(`$ … » ✎ ▣ ◇`), 구간별 `▸ N개 접힘`, 근거에 명령·실패 수·토큰, 목록 토큰 열. 사진·orch 항목 머리 기호 정리(`▣`, `○`). quota 기록은 같은 프로젝트의 다음 작업 하나에만 붙인다.
- 실측: 2026-12 rollout 전체에서 item 종류 AgentMessage 315, CommandExecution 857, Extension 254(clock.sleep 244, web.search 10), FileChange 1, ImageView 16, McpToolCall 2, Reasoning 482. AgentMessage `phase`는 commentary/final_answer.
- 검증: 테스트 30개(경고 0, clippy 0). 실데이터 스레드에서 codex가 보고한 커밋 `e120d27 5780e61`과 근거 줄이 일치했다. 스크린샷 `.shots/stage2-real-thread-93x37.png`(커밋하지 않음)를 claude가 열어 확인했다.
- 남은 문제: agy는 실행 중 단계가 없다(단계 5에서 대화 db 추정 연결). claude 쪽(요청·판단·확인·보고)은 단계 3.

### 2026-12-02 CI 수정 검토 및 단계 1 태그 준비
- 파일 앞 최대 64바이트를 비교하는 교체 감지와 같은 inode 덮어쓰기 테스트를 검토했다. 명백한 오류는 없었다.
- 검증: `RUSTFLAGS="-D warnings" cargo test --release` 26개와 `git diff --check` 통과. 화면 변경이 없어 스크린샷은 해당 없음.
- 결정: 코드와 작업 기록을 지정한 두 커밋으로 나누고 강제 옵션 없이 push한다. CI 통과 시 해당 커밋에 주석 태그 `v0.1.0`을 만들어 push한다. GitHub 릴리스는 만들지 않는다.
- 남은 문제: push·CI·태그 결과는 최종 보고에 남긴다.

### 2026-12-02 단계 1 검토 · 커밋 · push
- d6cd820 이후 전체 변경을 검토했다. 재시도 실행의 사진 근거를 실행 구간으로 제한하고, 실행 범위가 겹칠 때 작업 커밋을 중복 집계하지 않게 했다. 파일 캐시에 나노초 수정 시각을 포함하고 겹침 경고에 결과·로그 혼합 가능성을 적었다. README에 현재 구현 범위와 데모의 예정 기능을 구분했다.
- 검증: 경고를 오류로 처리한 release 테스트 26개, 적용된 orch의 훅 검사 16개, 패치 역적용 dry-run, diff 공백 검사를 통과했다. 이 환경은 ps 실행을 차단하므로 상태 테스트는 사라진 pid의 확인 결과를 캐시에 주입한다.
- 실데이터 작업 2개를 화면·show last·JSON으로 읽었다. 스크린샷: `.shots/after-stage1-review-{jobs,thread,commits}-93x37.svg`, `.shots/after-stage1-review-jobs-93x37-dark.svg`, `.shots/after-stage1-review-jobs-83x55.svg`. 기본 PNG 변환 실패 뒤 글꼴을 지정해 같은 이름의 PNG 5개를 만들고 jobs 화면을 확인했다. 실데이터 이미지는 커밋하지 않는다.
- 결정: 사용자 지정 순서로 세 커밋을 만들고 강제 옵션 없이 push한 뒤 CI를 확인한다. AI_DOC은 수정하지 않고 태그도 만들지 않는다.
- 남은 문제: 현재 실제 작업은 close 이전이어서 실제 close 이후 보존 확인은 종료 후 필요하다. 합성 훅 시험에서는 close 이후 archive 보존을 확인했다. push·CI 결과는 최종 보고에 남긴다.

### 2026-12-02 단계 1: orch 기록 훅과 실데이터 읽기
- orch 기록 훅을 만들었다(`orch/synapse-hook.patch`, +104줄). 이벤트: quota, job_open, run_start, exec_begin, exec_end, run_fail, wait_done, job_close, shot, error. 지시·결과·로그는 archive로 복사하고 사진은 하드링크한다. 실행 ID는 창의 명령줄 인자로 넘긴다. 실행 전후 git 상태를 적는다.
- `orch/test-hook.sh`: 가짜 codex·agy·osascript·screencapture·ps로 전체 흐름을 돌려 17개 검사 통과(이벤트 순서, 4KB 미만, 세션 ID, 종료 코드, 커밋 전후 head, close 뒤 archive 보존, 0700/0600 권한, 재시도 시도 번호, `AGENT_SYNAPSE=0`, 쓰기 불가 기록 폴더, **원래 orch와 출력 동일**).
- 2026-12-02 19:16 열린 작업 탭이 없음을 확인하고 `AI_DOC/bin/orch`에 적용했다(같은 폴더 임시 파일 → mv). 첫 실제 기록은 `orch quota`.
- synapse: `src/journal.rs`(증분 읽기), `src/store.rs`(상태 기계·스레드 조립·캐시), `src/show.rs`(`synapse show`, `--json`). 실데이터 화면은 1초마다 다시 읽는다. claude 세션 연결 전이라 요청·확인 칸은 `claude 세션 연결 전`으로 보인다. 명령 단계·토큰은 단계 2.
- 검증: `RUSTFLAGS="-D warnings" cargo test --release` 25개 통과(기록 읽기·상태 표·겹침·기록 일부·show·json 포함), clippy 경고 0.
- 완료 확인(claude, 실데이터): 이번 커밋을 맡은 codex 작업 두 개(agent-synapse·AI_DOC)가 그대로 기록됐다. `orch close`로 `.runs/`가 지워진 뒤에도 archive에 지시·결과·로그·사진이 남고 `synapse show`와 화면으로 읽혔다. 실행 전후 head로 커밋 3개가 근거에 잡혔고, AI_DOC 작업은 rc 0이지만 `커밋 0`으로 보여 실제로 커밋하지 않았음이 드러났다. 실행 중 화면에서 워커 로그 마지막 줄이 실시간으로 바뀌는 것도 확인했다.
- CI 실패 수정: Linux가 지운 파일의 inode 번호를 새 파일에 다시 써서 기록 파일 교체를 놓쳤다. 파일 앞 64바이트를 기억해 바뀌면 처음부터 다시 읽는다. 테스트는 같은 inode에 덮어쓰는 방식으로 바꿔 macOS에서도 재현한다.
- 남은 문제: 실행 중 로그 꼬리는 codex 출력(파일 내용 포함)을 그대로 보여 어수선하다. 단계 2에서 codex rollout의 명령 단위 항목으로 바꾼다.

### 2026-12-01 CI 첫 실패 수정
- 첫 push의 CI가 `src/tui/mod.rs`의 `unreachable call` 오류로 실패했다. CI의 최신 stable rustc가 `TestBackend`(오류 타입 `Infallible`)의 결과에 붙은 `map_err` 클로저를 도달 불가로 판정했다. 로컬 rustc 1.97.1에는 이 검사가 없어 통과했다.
- 수정: `let Ok(..) = ..`로 바로 꺼낸다. 로컬 `RUSTFLAGS="-D warnings" cargo test --release` 19개 통과, clippy 경고 0.
- 남은 문제: 로컬 rustc가 CI보다 낮으면 같은 일이 생긴다. push 뒤 CI 결과를 꼭 확인한다.

### 2026-12-01 원격 시작 이력 통합 및 push 준비
- origin/main의 ef52e0e는 사용자 본인이 작성한 README 제목 한 줄이며 커미터는 GitHub(web-flow)임을 확인했다. 로컬 main을 그 위로 rebase했다.
- README add/add 충돌은 로컬 내용으로 해결했다. 원격 전용 추가 줄은 없었고 LICENSE 변경도 없다. `.*.swp`를 별도 chore 커밋에 넣었으며 `docs/.SPEC.md.swp`는 추적하지 않는다.
- 검증: 전체 이력의 작성자가 사용자 본인이고 트레일러가 없음을 확인했다. 원격 시작 커밋 외 커미터도 사용자 본인이다. `RUSTFLAGS="-D warnings" cargo test --release` 19개와 `git diff --check`가 통과했다.
- 결정: 사용자 지시에 따라 강제 push 없이 main을 push하고 CI 완료를 확인한다. 화면 변경이 없어 스크린샷은 해당 없음.
- 남은 문제: push 및 CI 결과는 실행 후 최종 보고에 남긴다.

### 2026-12-01 단계 0 검토 및 로컬 커밋
- d3c52d8 이후 문서·코드·스크립트·CI·README를 검토했다. 실시간 실행이 `--view`·`--job`을 무시하던 오류를 고쳐 한 화면 출력과 같은 초기화 경로를 쓰게 했다.
- 검증: `RUSTFLAGS="-D warnings" cargo test --release` 19개 통과, `bash -n scripts/shot.sh`, `git diff --check` 통과. README 데모 이미지의 밝은 화면을 확인했다.
- 스크린샷: `.shots/review-stage0-{jobs,commits}-93x37.svg`, `.shots/review-stage0-jobs-93x37-dark.svg`, `.shots/review-stage0-jobs-83x55.svg`. 현재 환경에서 PNG 변환은 실패했고 실데이터가 없어 thread 촬영은 건너뛰었다. README에는 기존 합성 데모 PNG만 넣는다.
- 결정: 지정한 다섯 종류로 로컬 커밋한다. 기존 세 커밋의 작성자·커미터가 사용자 git 설정과 같고 트레일러가 없음을 확인했다.
- 남은 문제: GitHub 저장소는 이미 공개 상태이며 main에 커밋이 있다. 사용자 지시에 따라 push와 이력 덮어쓰기를 중단한다. 로컬의 편집기 임시 파일 `docs/.SPEC.md.swp`는 커밋하지 않는다.

### 2026-12-01 틀 만들기 (단계 0) · 첫 push
- 실제 자리를 쟀다: 작업 탭 왼쪽 claude 121×55, 오른쪽 위 tokendex 93×17, 오른쪽 아래 synapse 93×37. Ghostty는 밝은 테마(`#e8e2d2`/`#121212`), `minimum-contrast = 6`, 데스크톱 알림 꺼짐. 명세 7절을 이 조건으로 다시 썼다(처음 60칸 추정은 축소된 스크린샷에서 잘못 잰 값).
- 명세 v2: 투명성 원칙(원본 경로, 주장 옆 근거, 빈 곳 표시, claude 확인, 커밋↔실행), 가독성 규칙, 스크롤 규칙(3줄 여유, 긴 항목 줄 단위, 펼치기 고정, 따라가기·`↓ 새 항목`, 주요 항목 이동), 형상관리 연결(6.5), 저장소 운영(14절), 단계 재배치(틀을 단계 0으로).
- 코드: `src/{model,fmt,text,demo}.rs`, `src/tui/{mod,draw,layout,scroll,theme,screenshot}.rs`. 데모 데이터로 작업 목록·흐름 요약·스레드·커밋·도움말이 동작한다. 의존성은 `ratatui`, `chrono`, `unicode-width`뿐이다.
- 검증: `cargo build --release` 경고 0, `cargo test --release` 19개 통과(6개 크기 렌더, 줄 폭, 스크롤 규칙, 펼치기 고정). 스크린샷 `docs/images/{jobs,thread,commits}-93x37.png`, `jobs-93x37-dark.png`를 claude가 열어 밝은 테마 가독성을 확인했다.
- 결정: 저장소 기여자는 사용자 한 명뿐(사용자 지시). 태그는 단계 1부터. 화면 문구는 한국어.
- 남은 문제: `o`·`y`·`Y`·`l`(원본 열기·복사·로그)과 찾기는 실데이터가 생기는 단계 1 이후에 넣는다. orch 훅 적용은 열린 작업 탭이 없을 때 한다.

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
- 결정(claude): orch 훅은 열린 작업 탭이 하나도 없을 때 적용하고, 훅 적용 전에 시작된 작업은 `기록 일부`로 보여 준다(명세 6.2, 13). 확인 당시 다른 프로젝트의 codex 워커가 orch로 실행 중이었고, orch 파일은 11-30 이후 바뀌지 않았다.
- 남은 문제: 파일 수정 전용 item이 있는 rollout 표본과 agy 대화의 정확한 연결 방법.

### 2026-12-01 명세 작성 (단계 0)
- `docs/SPEC.md` 초안 v1 작성. 목적, 기록 계층(orch 훅), 이벤트 형식, 저장 구조, 연결 방법, 화면 3개(실시간·기록·스레드), 명령, 코드 구조, 품질 기준, 개발 단계 1~5.
- 결정: 기록은 orch가 `jq`로 `~/.agent-synapse/journal/*.jsonl`에 쓰고 본문은 archive로 복사한다. synapse는 읽기 전용. `.runs/` 감시와 codex 로그 역추적은 기록 누락·정보 부족으로 주 방식에서 뺐다.
- 확인한 사실: codex 0.160.1 워커 로그에 `session id: <uuid>` 줄이 있다. orch를 부른 셸에 `CLAUDE_CODE_SESSION_ID`가 있다. codex rollout의 `event_msg`/`item_completed`에 `AgentMessage`, `CommandExecution`(command, exit_code, duration), `Reasoning` 항목이 있다.
- 남은 문제: agy 워커 대화의 정확한 연결 방법(현재는 프로젝트·시간 추정), 파일 수정 전용 item.type·필드는 2026-12 rollout 40개에서 관측되지 않았고 `apply_patch` 호출도 없어 미확인이다. 셸 수정은 `CommandExecution`으로 남는다. 전용 item이 있는 표본이 필요하다.
