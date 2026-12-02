use crate::fmt;
use crate::model::{
    Actor, Commit, Data, Flow, Item, ItemKind, Job, Repo, Run, RunState, Step, StepKind,
};
use crate::text;

fn item(kind: ItemKind, from: Actor, to: Option<Actor>, at: i64, tag: &str, body: &str) -> Item {
    Item {
        kind,
        from,
        to,
        role: None,
        at,
        until: None,
        tag: tag.into(),
        meta: None,
        body: body.into(),
        steps: Vec::new(),
        evidence: None,
        failed: false,
        source: None,
        log: None,
    }
}

fn request(at: i64, body: &str) -> Item {
    item(
        ItemKind::Request,
        Actor::User,
        Some(Actor::Claude),
        at,
        "요청",
        body,
    )
}

fn note(at: i64, body: &str, quota: &str) -> Item {
    let mut it = item(ItemKind::Note, Actor::Claude, None, at, "판단", body);
    it.meta = Some(quota.into());
    it
}

fn instruction(at: i64, role: &str, agent: Actor, body: &str) -> Item {
    let mut it = item(
        ItemKind::Instruction,
        Actor::Claude,
        Some(agent),
        at,
        "지시",
        body,
    );
    it.role = Some(role.into());
    it
}

fn work(
    at: i64,
    until: Option<i64>,
    role: &str,
    agent: Actor,
    meta: &str,
    steps: Vec<Step>,
) -> Item {
    let mut it = item(ItemKind::Work, agent, None, at, "작업", "");
    it.role = Some(role.into());
    it.until = until;
    it.meta = Some(meta.into());
    it.steps = steps;
    it
}

fn result(at: i64, role: &str, agent: Actor, state: RunState, body: &str, evidence: &str) -> Item {
    let tag = match state {
        RunState::Done => "✓ rc 0".to_string(),
        other => other.label(),
    };
    let mut it = item(ItemKind::Result, agent, Some(Actor::Claude), at, &tag, body);
    it.role = Some(role.into());
    it.evidence = Some(evidence.into());
    it.failed = state.failed();
    it
}

fn shot(at: i64, name: &str) -> Item {
    item(ItemKind::Shot, Actor::Orch, None, at, "사진", name)
}

fn check(at: i64, body: &str) -> Item {
    item(ItemKind::Check, Actor::Claude, None, at, "확인", body)
}

fn close(at: i64, body: &str) -> Item {
    item(ItemKind::Orch, Actor::Orch, None, at, "정리", body)
}

fn report(at: i64, body: &str) -> Item {
    item(
        ItemKind::Report,
        Actor::Claude,
        Some(Actor::User),
        at,
        "보고",
        body,
    )
}

fn cmd(text: &str, rc: Option<i32>, secs: Option<f64>) -> Step {
    Step {
        kind: StepKind::Command,
        text: text.into(),
        rc,
        secs,
    }
}

fn note_step(kind: StepKind, text: &str) -> Step {
    Step {
        kind,
        text: text.into(),
        rc: None,
        secs: None,
    }
}

fn wait(times: usize, secs: f64) -> Step {
    Step {
        kind: StepKind::Wait,
        text: format!("대기 {times}회"),
        rc: Some(0),
        secs: Some(secs),
    }
}

fn run(
    role: &str,
    agent: Actor,
    state: RunState,
    started: i64,
    secs: Option<i64>,
    tokens: Option<u64>,
) -> Run {
    Run {
        id: format!("{started}.{role}.1"),
        role: role.into(),
        agent,
        state,
        started,
        ended: secs.map(|s| started + s),
        tokens,
        last_step: None,
        overlap: false,
        rc: secs.map(|_| match state {
            RunState::Failed(rc) => rc,
            _ => 0,
        }),
        archive: None,
        codex_session: None,
        commits: Vec::new(),
    }
}

fn flow(thread: &[Item]) -> Flow {
    let find = |k: ItemKind| thread.iter().find(|i| i.kind == k);
    Flow {
        linked: true,
        request: find(ItemKind::Request).map(|i| text::one_line(&i.body)),
        instruction: find(ItemKind::Instruction).map(|i| text::one_line(&i.body)),
        result: find(ItemKind::Result).map(|i| text::first_line(&i.body)),
        evidence: find(ItemKind::Result).and_then(|i| i.evidence.clone()),
        check: find(ItemKind::Check).map(|i| i.body.clone()),
    }
}

fn job(
    project: &str,
    name: &str,
    started: i64,
    ended: Option<i64>,
    runs: Vec<Run>,
    thread: Vec<Item>,
) -> Job {
    let commands = thread
        .iter()
        .flat_map(|i| &i.steps)
        .filter(|s| s.kind == StepKind::Command)
        .count();
    let failed_commands = thread
        .iter()
        .flat_map(|i| &i.steps)
        .filter(|s| s.rc.is_some_and(|rc| rc != 0))
        .count();
    let shots = thread.iter().filter(|i| i.kind == ItemKind::Shot).count();
    let id = format!(
        "{}-{:04x}",
        fmt::stamp(started),
        (started as u64 * 2654435761) % 0xffff
    );
    Job {
        id,
        project: project.into(),
        name: name.into(),
        started,
        ended,
        stage: Some(1),
        partial: false,
        imported: false,
        runs,
        commits: Vec::new(),
        shots,
        commands: Some(commands),
        failed_commands,
        closed: ended,
        claude_session: Some("4b1d9e2c-demo".into()),
        flow: flow(&thread),
        thread,
    }
}

const RELEASE: &str = "# v1.2.0 릴리스

사용자가 \"릴리스 만들어\"라고 직접 요청했다. AGENTS.md 형상관리 규칙을 따른다. 릴리스 본문에 AI 표기를 넣지 않는다.

1. main CI(`gh run list --branch main --limit 1`)가 끝날 때까지 60초 간격으로 기다린다. 실패하면 릴리스하지 말고 실패 작업과 로그 마지막 20줄을 보고한다.
2. `gh release create v1.2.0 --target main --title \"Weather 1.2\" --notes-file <파일>`.
   - 본문은 한국어로, v1.1.0 본문 형식(첫 줄 앱 소개, 바뀐 점 1~2단락, 설치 한 줄)을 따른다.
   - 바뀐 점: 지역 검색, 하단 탭 간격, 캐시 만료 버그 수정.
3. 릴리스 페이지의 자산(apk, dmg)이 모두 올라갔는지 확인한다.

## 완료 조건
- 릴리스 페이지가 열리고 자산 2개가 보인다.
- 작업 트리가 깨끗하다.

## 결과 (10줄 이내)
릴리스 URL, 자산 목록, CI 결과.";

const UI: &str = "# 하단 탭 간격 조정

하단 탭 간격을 8에서 12로 바꾸고, 바꾼 뒤 80칸과 140칸에서 스크린샷을 남긴다.

- 대상: `src/ui/tabs.rs`, `src/ui/theme.rs`
- 테스트: `cargo test --release` 통과, 렌더 테스트의 기대값도 함께 고친다.
- 스크린샷: `scripts/shot.sh after-tab-gap` (80x30, 140x45)
- 커밋은 기능과 테스트를 나눠 두 개로 한다. AI 표기를 넣지 않는다.

```
tab_gap: 8 -> 12
```

## 완료 조건
- 두 크기 모두 탭 글자가 잘리지 않는다.
- 테스트 통과, 경고 0개.

## 결과 (10줄 이내)
커밋 해시, 바꾼 파일, 스크린샷 경로.";

pub fn fixed_now() -> i64 {
    use chrono::TimeZone;
    chrono::Local
        .with_ymd_and_hms(2026, 12, 1, 21, 40, 0)
        .single()
        .unwrap()
        .timestamp()
}

pub fn data(now: i64) -> Data {
    let mut jobs = Vec::new();

    let t = now - 63;
    let mut review = run(
        "review",
        Actor::Codex,
        RunState::Running,
        t,
        None,
        Some(6_100),
    );
    review.last_step = Some("$ cargo test --release".into());
    let mut docs = run("docs", Actor::Agy, RunState::Running, t + 1, None, None);
    docs.last_step = Some("자료를 읽는 중".into());
    let mut test = run("test", Actor::Codex, RunState::Waiting, t + 60, None, None);
    test.last_step = Some("창을 여는 중".into());
    jobs.push(job(
        "notes-cli",
        "명세 검토",
        t,
        None,
        vec![review, docs, test],
        vec![
            request(t - 77, "명세를 한 번 더 검토해 줘. 빠진 데가 있으면 고치고."),
            note(t - 27, "검토는 codex, 자료 확인은 agy에게 맡긴다.", "quota 5h 41% · 7d 12% → 단계 1"),
            instruction(t, "review", Actor::Codex, "# 명세 검토\n\n- 대상: `docs/SPEC.md`\n- 명백한 오류는 고치고 커밋한다.\n- 판단이 필요한 것만 보고한다.\n\n## 결과 (10줄 이내)\n커밋 해시, 고친 것, 판단이 필요한 것."),
            instruction(t + 1, "docs", Actor::Agy, "# 자료 확인\n\n명세 6.3의 로그 형식이 최신 버전 문서와 같은지 확인한다. 출처 URL을 함께 적는다."),
            work(t + 2, None, "review", Actor::Codex, "gpt-6.1-sol · low", vec![
                cmd("sed -n '1,120p' docs/SPEC.md", Some(0), Some(0.1)),
                cmd("rg -n \"session id\" docs", Some(0), Some(0.1)),
                cmd("cargo test --release", None, None),
            ]),
            work(t + 3, None, "docs", Actor::Agy, "agy는 실행 중 단계를 남기지 않는다 · 끝나면 결과와 로그가 붙는다", Vec::new()),
        ],
    ));

    let t = now - 761;
    let mut git = run(
        "git",
        Actor::Codex,
        RunState::Running,
        t,
        None,
        Some(18_200),
    );
    git.last_step = Some("$ gh run list --branch main --limit 1".into());
    jobs.push(job(
        "weather-app",
        "릴리스 v1.2",
        t,
        None,
        vec![git],
        vec![
            request(t - 59, "릴리스 만들어"),
            note(
                t - 29,
                "형상관리는 codex에게 맡긴다.",
                "quota 5h 38% · 7d 12% → 단계 1",
            ),
            instruction(t, "git", Actor::Codex, RELEASE),
            work(
                t + 2,
                None,
                "git",
                Actor::Codex,
                "gpt-6.1-sol · low",
                vec![
                    cmd("git status --short", Some(0), Some(0.1)),
                    cmd("gh run list --branch main --limit 1", Some(0), Some(0.8)),
                    wait(3, 182.0),
                    cmd("gh run list --branch main --limit 1", None, None),
                ],
            ),
        ],
    ));

    let t = now - 7_900;
    let steps = vec![
        note_step(
            StepKind::Message,
            "하단 탭 간격 값을 찾아 바꾸고 스크린샷으로 확인하겠습니다.",
        ),
        cmd("rg -n \"tab_gap\" src", Some(0), Some(0.2)),
        cmd("sed -n '1,80p' src/ui/tabs.rs", Some(0), Some(0.1)),
        note_step(StepKind::File, "src/ui/tabs.rs (+1 −1)"),
        note_step(StepKind::File, "src/ui/theme.rs (+3 −1)"),
        cmd("cargo build --release", Some(0), Some(24.6)),
        cmd("cargo test --release", Some(101), Some(41.0)),
        cmd(
            "sed -n '200,260p' src/ui/render_tests.rs",
            Some(0),
            Some(0.1),
        ),
        cmd(
            "python3 - <<'EOF' (render test expectations)",
            Some(0),
            Some(0.1),
        ),
        cmd("cargo test --release", Some(0), Some(38.2)),
        cmd("scripts/shot.sh after-tab-gap", Some(0), Some(6.1)),
        note_step(StepKind::Image, ".shots/after-tab-gap-80x30.png 봄"),
        cmd("git add src/ui/tabs.rs src/ui/theme.rs", Some(0), Some(0.1)),
        cmd(
            "git commit -m \"feat: widen bottom tab gap\"",
            Some(0),
            Some(0.2),
        ),
        cmd("git add src/ui/render_tests.rs", Some(0), Some(0.1)),
        cmd(
            "git commit -m \"test: cover tab gap at 80 columns\"",
            Some(0),
            Some(0.2),
        ),
        cmd("git log --oneline -2", Some(0), Some(0.1)),
    ];
    let mut ui = job(
        "weather-app",
        "UI 정리",
        t,
        Some(t + 262),
        vec![run(
            "ui",
            Actor::Codex,
            RunState::Done,
            t,
            Some(262),
            Some(31_500),
        )],
        vec![
            request(t - 72, "하단 탭 간격이 좁아 보여. 넓혀 줘"),
            note(
                t - 31,
                "UI 수정은 codex에게 맡긴다. 스크린샷으로 확인한다.",
                "quota 5h 14% · 7d 10% → 단계 1",
            ),
            instruction(t, "ui", Actor::Codex, UI),
            work(
                t + 2,
                Some(t + 258),
                "ui",
                Actor::Codex,
                "gpt-6.1-sol · low · 세션 0f3c9a7e",
                steps,
            ),
            result(
                t + 262,
                "ui",
                Actor::Codex,
                RunState::Done,
                "하단 탭 간격을 12로 바꾸고 커밋했다.\n\n- 커밋: `59d2a8f` feat: widen bottom tab gap, `ac831e6` test: cover tab gap at 80 columns\n- 바꾼 파일: `src/ui/tabs.rs`, `src/ui/theme.rs`, `src/ui/render_tests.rs`\n- 스크린샷: `.shots/after-tab-gap-80x30.png`, `.shots/after-tab-gap-140x45.png`\n- 첫 테스트는 렌더 기대값 때문에 실패했고, 기대값을 고친 뒤 통과했다.",
                "커밋 2 (59d2a8f ac831e6) · 명령 14 (실패 1) · 사진 1 · 토큰 31.5k",
            ),
            shot(t + 263, "ui-done.png"),
            check(t + 280, "out.md 읽음 · 사진 1장 봄"),
            close(t + 300, "close · 정리 완료"),
            report(
                t + 320,
                "하단 탭 간격을 12로 넓혔습니다. 80칸·140칸 스크린샷을 확인했고 커밋 2개를 남겼습니다.",
            ),
        ],
    );
    ui.commits = vec!["59d2a8f".into(), "ac831e6".into()];
    jobs.push(ui);

    let t = now - 9_700;
    jobs.push(job(
        "notes-cli",
        "요금표 조사",
        t,
        Some(t + 31),
        vec![run("research", Actor::Agy, RunState::Failed(1), t, Some(31), Some(2_000))],
        vec![
            request(t - 40, "요금표가 최신인지 확인해 줘"),
            note(t - 12, "조사는 agy에게 맡긴다.", "quota 5h 9% · 7d 9% → 단계 1"),
            instruction(t, "research", Actor::Agy, "# 요금표 확인\n\n`src/pricing.rs`의 단가가 공식 가격 페이지와 같은지 확인하고, 다른 항목과 출처 URL을 적는다."),
            work(t + 1, Some(t + 31), "research", Actor::Agy, "agy는 실행 중 단계를 남기지 않는다", Vec::new()),
            result(t + 31, "research", Actor::Agy, RunState::Failed(1), "결과 파일이 비어 있다. 로그 마지막 줄:\n```\nError: request timed out after 30s\n```", "명령 기록 없음 (agy) · 사진 1"),
            shot(t + 32, "research-done.png"),
            check(t + 50, "로그 읽음 · 다시 실행하지 않음"),
            close(t + 60, "close · 실패 파일 보존"),
            report(t + 75, "agy 조사가 시간 초과로 실패했습니다. 다시 시도할지 정해 주세요."),
        ],
    ));

    let t = now - 26 * 3600;
    let mut photo = job(
        "photo-sorter",
        "중복 사진 찾기",
        t,
        Some(t + 675),
        vec![
            run(
                "impl",
                Actor::Codex,
                RunState::Done,
                t,
                Some(550),
                Some(41_200),
            ),
            run(
                "review",
                Actor::Codex,
                RunState::Done,
                t + 555,
                Some(120),
                Some(17_000),
            ),
        ],
        vec![
            request(
                t - 90,
                "같은 사진이 여러 폴더에 있으면 찾아서 보여 주는 기능 만들어",
            ),
            note(
                t - 40,
                "구현과 검토를 나눠 codex에게 맡긴다.",
                "quota 5h 55% · 7d 20% → 단계 2",
            ),
            instruction(
                t,
                "impl",
                Actor::Codex,
                "# 중복 사진 찾기\n\n해시(크기 → 앞 64KB → 전체) 단계로 중복을 찾는 `dupes` 명령을 만든다. 결과는 묶음마다 경로를 나열한다.",
            ),
            work(
                t + 2,
                Some(t + 548),
                "impl",
                Actor::Codex,
                "gpt-6.1-sol · medium",
                vec![
                    cmd("cargo new --lib dupes", Some(0), Some(0.4)),
                    cmd("cargo test --release", Some(0), Some(52.3)),
                    cmd(
                        "git commit -m \"feat: find duplicate photos\"",
                        Some(0),
                        Some(0.2),
                    ),
                    cmd(
                        "git commit -m \"test: cover partial hash collisions\"",
                        Some(0),
                        Some(0.2),
                    ),
                ],
            ),
            result(
                t + 550,
                "impl",
                Actor::Codex,
                RunState::Done,
                "`dupes` 명령을 만들었다. 3단계 해시로 1만 장에서 1.8초.",
                "커밋 2 (c3d4e5f 9a8b7c6) · 명령 4 (실패 0) · 사진 0 · 토큰 41.2k",
            ),
            instruction(
                t + 555,
                "review",
                Actor::Codex,
                "# 검토\n\n`c3d4e5f..9a8b7c6` 범위를 검토한다. 명백한 오류는 고치고 커밋, 판단이 필요한 것만 보고한다.",
            ),
            work(
                t + 557,
                Some(t + 673),
                "review",
                Actor::Codex,
                "gpt-6.1-sol · low",
                vec![
                    cmd("git diff c3d4e5f~1..9a8b7c6 --stat", Some(0), Some(0.1)),
                    cmd("cargo clippy --release", Some(0), Some(31.0)),
                    cmd(
                        "git commit -m \"fix: skip unreadable files\"",
                        Some(0),
                        Some(0.2),
                    ),
                ],
            ),
            result(
                t + 675,
                "review",
                Actor::Codex,
                RunState::Done,
                "읽을 수 없는 파일에서 멈추는 문제를 고쳤다. 판단이 필요한 것 없음.",
                "커밋 1 (5e6f7a8) · 명령 3 (실패 0) · 사진 0 · 토큰 17.0k",
            ),
            check(t + 690, "out.md 2개 읽음"),
            close(t + 700, "close · 정리 완료"),
            report(
                t + 720,
                "중복 사진 찾기를 만들고 검토까지 마쳤습니다. 커밋 3개입니다.",
            ),
        ],
    );
    photo.commits = vec!["c3d4e5f".into(), "9a8b7c6".into(), "5e6f7a8".into()];
    photo.stage = Some(2);
    jobs.push(photo);

    let t = now - 28 * 3600;
    let mut partial = job(
        "photo-sorter",
        "썸네일 캐시",
        t,
        Some(t + 1_800),
        vec![run("test", Actor::Codex, RunState::Stopped, t, None, None)],
        vec![
            work(
                t,
                None,
                "test",
                Actor::Codex,
                "기록 일부 · 훅을 넣기 전에 시작된 작업이라 지시가 남지 않았다",
                Vec::new(),
            ),
            close(t + 1_800, "close · 실행 중이던 창을 닫음"),
        ],
    );
    partial.partial = true;
    partial.stage = None;
    jobs.push(partial);

    let t = now - 50 * 3600;
    let mut a = run(
        "docs",
        Actor::Codex,
        RunState::Done,
        t,
        Some(140),
        Some(9_800),
    );
    let mut b = run(
        "docs",
        Actor::Codex,
        RunState::Done,
        t + 20,
        Some(130),
        Some(9_100),
    );
    a.overlap = true;
    b.overlap = true;
    jobs.push(job(
        "notes-cli",
        "문서 번역",
        t,
        Some(t + 150),
        vec![a, b],
        vec![
            request(t - 30, "README를 영어로 옮겨 줘"),
            instruction(t, "docs", Actor::Codex, "# README 번역\n\n`README.md`를 영어로 옮긴다."),
            instruction(t + 20, "docs", Actor::Codex, "# 사용법 번역\n\n`docs/usage.md`를 영어로 옮긴다."),
            result(t + 140, "docs", Actor::Codex, RunState::Done, "겹침 · 같은 역할(docs)이 동시에 실행되어 결과·로그가 섞였을 수 있음.\n\nREADME를 영어로 옮겼다.", "커밋 1 · 명령 2 (실패 0) · 사진 0 · 토큰 9.8k"),
            result(t + 150, "docs", Actor::Codex, RunState::Done, "겹침 · 같은 역할(docs)이 동시에 실행되어 결과·로그가 섞였을 수 있음.\n\n사용법 문서를 영어로 옮겼다.", "커밋 1 · 명령 2 (실패 0) · 사진 0 · 토큰 9.1k"),
            check(t + 170, "확인 기록 없음"),
        ],
    ));

    let older = [
        (
            "weather-app",
            "지역 검색 추가",
            3,
            15,
            RunState::Done,
            512,
            44_100,
        ),
        (
            "photo-sorter",
            "EXIF 날짜 읽기",
            3,
            11,
            RunState::Done,
            301,
            22_800,
        ),
        ("notes-cli", "태그 필터", 4, 20, RunState::Done, 420, 30_200),
        (
            "weather-app",
            "캐시 만료 버그",
            4,
            14,
            RunState::Failed(101),
            95,
            12_400,
        ),
        (
            "photo-sorter",
            "README 정리",
            5,
            22,
            RunState::Empty,
            133,
            8_700,
        ),
        (
            "notes-cli",
            "내보내기 형식",
            5,
            16,
            RunState::Done,
            388,
            27_500,
        ),
        (
            "weather-app",
            "의존성 정리",
            6,
            10,
            RunState::Done,
            240,
            15_900,
        ),
    ];
    for (i, (project, name, days, hour, state, secs, tokens)) in older.into_iter().enumerate() {
        let day = chrono::DateTime::from_timestamp(now, 0)
            .unwrap()
            .with_timezone(&chrono::Local)
            .date_naive();
        use chrono::TimeZone;
        let t = chrono::Local
            .from_local_datetime(
                &(day - chrono::Duration::days(days))
                    .and_hms_opt(hour as u32, 0, 0)
                    .unwrap(),
            )
            .single()
            .unwrap()
            .timestamp();
        let role = if i % 3 == 0 { "impl" } else { "fix" };
        let summary = if state == RunState::Empty {
            String::new()
        } else if state.failed() {
            "테스트가 실패해 커밋하지 않았다. 실패한 테스트: cache::expires_after_ttl".to_string()
        } else {
            format!("{name} 작업을 마치고 커밋했다.")
        };
        let mut j = job(
            project,
            name,
            t,
            Some(t + secs),
            vec![run(role, Actor::Codex, state, t, Some(secs), Some(tokens))],
            vec![
                request(t - 60, &format!("{name} 해 줘")),
                instruction(
                    t,
                    role,
                    Actor::Codex,
                    &format!("# {name}\n\n완료 조건: 테스트 통과, 경고 0개."),
                ),
                result(
                    t + secs,
                    role,
                    Actor::Codex,
                    state,
                    &summary,
                    if state.failed() {
                        "커밋 0 · 명령 6 (실패 1) · 사진 0"
                    } else {
                        "커밋 1 · 명령 6 (실패 0) · 사진 0"
                    },
                ),
                check(t + secs + 20, "out.md 읽음"),
            ],
        );
        if !state.failed() {
            j.commits = vec![format!("{:07x}", (t as u64 * 40503) & 0x0fff_ffff)];
        }
        jobs.push(j);
    }

    for job in &mut jobs {
        if job.project == "weather-app"
            && matches!(job.name.as_str(), "지역 검색 추가" | "의존성 정리")
        {
            let hashes = if job.name == "지역 검색 추가" {
                vec!["d82f6a1", "4bc19e7", "a73d05c", "6f20b9e", "91ce4d8"]
            } else {
                vec!["b59e2c4", "08ad713", "e6c94b2", "3fa81d0", "c27b605"]
            };
            job.commits = hashes.iter().map(|h| (*h).into()).collect();
            job.runs[0].commits = job.commits.clone();
            for item in &mut job.thread {
                if item.kind == ItemKind::Result {
                    item.evidence = Some(format!(
                        "커밋 5 ({}) · 명령 6 (실패 0) · 사진 0",
                        hashes.join(" ")
                    ));
                }
            }
        } else if job.project == "weather-app" {
            job.runs[0].commits = job.commits.clone();
        }
    }

    let repos = data_repos(&jobs, now);
    jobs.sort_by_key(|j| std::cmp::Reverse(j.started));
    Data { jobs, repos }
}

fn data_repos(jobs: &[Job], now: i64) -> Vec<Repo> {
    let subjects = [
        ("d82f6a1", "feat: search cities by postal code", 138, 12),
        ("4bc19e7", "fix: debounce location suggestions", 27, 9),
        ("a73d05c", "test: cover empty city responses", 72, 2),
        ("6f20b9e", "feat: remember recently used cities", 83, 16),
        ("91ce4d8", "docs: explain location permissions", 31, 4),
        ("b59e2c4", "refactor: isolate forecast client", 156, 119),
        ("08ad713", "fix: remove unused date dependency", 8, 47),
        ("e6c94b2", "test: cover forecast request timeout", 64, 5),
        ("3fa81d0", "refactor: share temperature parsing", 42, 33),
        ("c27b605", "docs: document supported API fields", 26, 7),
        ("59d2a8f", "feat: widen bottom tab gap", 5, 1),
        ("ac831e6", "test: cover tab gap at 80 columns", 12, 0),
        ("c3d4e5f", "feat: find duplicate photos", 184, 3),
        ("9a8b7c6", "test: cover partial hash collisions", 61, 0),
        ("5e6f7a8", "fix: skip unreadable files", 9, 2),
    ];
    let mut repos: Vec<Repo> = ["notes-cli", "photo-sorter", "weather-app"]
        .into_iter()
        .map(|p| Repo {
            project: p.into(),
            branch: "main".into(),
            upstream: Some("origin/main".into()),
            ahead: 0,
            behind: 0,
            dirty: 0,
            commits: Vec::new(),
        })
        .collect();
    for job in jobs {
        let Some(repo) = repos.iter_mut().find(|r| r.project == job.project) else {
            continue;
        };
        let role = job
            .runs
            .first()
            .map(|r| format!("{}·{}", r.agent.name(), r.role))
            .unwrap_or_default();
        for (n, hash) in job.commits.iter().enumerate() {
            let (subject, added, removed) = subjects
                .iter()
                .find(|s| s.0 == hash)
                .map(|s| (s.1.to_string(), s.2, s.3))
                .unwrap_or_else(|| (format!("feat: {}", job.name), 20 + n as u32 * 7, 4));
            repo.commits.push(Commit {
                hash: hash.clone(),
                subject,
                at: job.ended.unwrap_or(job.started) - (job.commits.len() - n) as i64 * 30,
                job: Some(job.id.clone()),
                by: Some(format!("{role} › {}", job.name)),
                added,
                removed,
                pushed: true,
                recorded: true,
            });
        }
    }
    if let Some(weather) = repos.iter_mut().find(|r| r.project == "weather-app") {
        for (hash, subject, at, pushed, recorded, added, removed) in [
            (
                "7a1e9f0",
                "docs: clarify forecast refresh rate",
                now - 1800,
                false,
                true,
                11,
                3,
            ),
            (
                "f04c8b6",
                "fix: align hourly temperature units",
                now - 2400,
                false,
                true,
                19,
                8,
            ),
            (
                "2e9a7d1",
                "feat: render daily forecast cards",
                now - 7 * 86400,
                true,
                false,
                213,
                18,
            ),
            (
                "84bf0c3",
                "feat: add weather service adapter",
                now - 7 * 86400 - 3600,
                true,
                false,
                187,
                6,
            ),
        ] {
            weather.commits.push(Commit {
                hash: hash.into(),
                subject: subject.into(),
                at,
                job: None,
                by: None,
                added,
                removed,
                pushed,
                recorded,
            });
        }
        weather.ahead = 2;
        weather.dirty = 2;
    }
    for repo in &mut repos {
        repo.commits.sort_by_key(|c| std::cmp::Reverse(c.at));
    }
    repos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_covers_every_state_the_screens_must_show() {
        let d = data(1_764_600_000);
        let states: Vec<RunState> = d
            .jobs
            .iter()
            .flat_map(|j| j.runs.iter().map(|r| r.state))
            .collect();
        assert!(states.contains(&RunState::Running));
        assert!(states.contains(&RunState::Done));
        assert!(states.iter().any(|s| matches!(s, RunState::Failed(_))));
        assert!(states.contains(&RunState::Stopped));
        assert!(d.jobs.iter().any(|j| j.partial));
        assert!(d.jobs.iter().any(|j| j.runs.iter().any(|r| r.overlap)));
        assert!(
            d.repos
                .iter()
                .any(|r| r.commits.iter().any(|c| c.job.is_none()))
        );
        let ids: std::collections::HashSet<_> = d.jobs.iter().map(|j| j.id.clone()).collect();
        assert_eq!(ids.len(), d.jobs.len());
    }
}

#[cfg(test)]
mod screenshot_tests {
    use super::*;
    use chrono::Timelike;

    #[test]
    fn demo_has_daytime_jobs_and_commit_labels() {
        let data = data(fixed_now());
        for job in &data.jobs {
            let hour = chrono::DateTime::from_timestamp(job.started, 0)
                .unwrap()
                .with_timezone(&chrono::Local)
                .hour();
            assert!((9..=23).contains(&hour), "{}: {hour}", job.name);
        }
        let repo = data
            .repos
            .iter()
            .find(|r| r.project == "weather-app")
            .unwrap();
        assert_eq!(repo.commits.len(), 16);
        assert!(
            repo.commits
                .iter()
                .any(|c| c.by.as_deref().is_some_and(|s| s.contains("codex·")))
        );
        assert!(repo.commits.iter().any(|c| c.by.is_none() && c.recorded));
        assert!(repo.commits.iter().any(|c| !c.recorded));
        assert!(repo.commits.iter().any(|c| !c.pushed));
        assert_eq!(
            repo.ahead,
            repo.commits.iter().filter(|c| !c.pushed).count() as u32
        );
        assert!(repo.commits[..2].iter().all(|c| !c.pushed));
        assert!(repo.commits[2..].iter().all(|c| c.pushed));
        assert!(repo.commits[..14].iter().all(|c| c.recorded));
        assert!(repo.commits[14..].iter().all(|c| !c.recorded));
        let subjects: std::collections::HashSet<_> =
            repo.commits.iter().map(|c| &c.subject).collect();
        let hashes: std::collections::HashSet<_> = repo.commits.iter().map(|c| &c.hash).collect();
        assert_eq!(subjects.len(), 16);
        assert_eq!(hashes.len(), 16);
        let days: std::collections::HashSet<_> = repo
            .commits
            .iter()
            .map(|c| {
                chrono::DateTime::from_timestamp(c.at, 0)
                    .unwrap()
                    .with_timezone(&chrono::Local)
                    .date_naive()
            })
            .collect();
        assert_eq!(days.len(), 4);
        for commit in repo.commits.iter().filter(|c| c.job.is_some()) {
            let job = data
                .jobs
                .iter()
                .find(|j| Some(&j.id) == commit.job.as_ref())
                .unwrap();
            assert!(job.commits.contains(&commit.hash));
            assert!(job.runs.iter().any(|r| r.commits.contains(&commit.hash)));
            assert!(job.thread.iter().any(|i| {
                i.evidence
                    .as_ref()
                    .is_some_and(|e| e.contains(&commit.hash))
            }));
        }
    }
}
