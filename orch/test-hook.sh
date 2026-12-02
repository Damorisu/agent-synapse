#!/usr/bin/env bash
set -euo pipefail

[[ $# -ge 1 && $# -le 2 ]] || { printf 'Usage: orch/test-hook.sh <orch> [baseline-orch]\n' >&2; exit 2; }
abs() { printf '%s/%s\n' "$(cd "$(dirname "$1")" && pwd)" "$(basename "$1")"; }
subject=$(abs "$1")
baseline=${2:+$(abs "$2")}

t=$(mktemp -d "${TMPDIR:-/tmp}/synapse-hook.XXXXXX")
trap 'rm -rf "$t"' EXIT
fails=0
pass() { printf 'ok   %s\n' "$1"; }
fail() { printf 'FAIL %s\n' "$1"; fails=$((fails + 1)); }
check() { if eval "$2"; then pass "$1"; else fail "$1"; fi; }

mkdir -p "$t/stub"
cat > "$t/stub/osascript" <<'EOF'
#!/usr/bin/env bash
if [[ ${1:-} == -l ]]; then echo "4242"; exit 0; fi
script=$(cat)
case $script in
  *"new tab in w"*) echo "win1 tab1" ;;
  *"count of terminals"*) cat "$STUB_TERMS" 2>/dev/null || echo 0 ;;
esac
EOF
cat > "$t/stub/screencapture" <<'EOF'
#!/usr/bin/env bash
for last; do :; done
printf 'png' > "$last"
EOF
printf '#!/usr/bin/env bash\nexit 0\n' > "$t/stub/sips"
cat > "$t/stub/ps" <<'EOF'
#!/usr/bin/env bash
case " $* " in *" tty= "*) echo ttys009 ;; *) exec /bin/ps "$@" ;; esac
EOF
cat > "$t/stub/codex" <<'EOF'
#!/usr/bin/env bash
out=
while [[ $# -gt 0 ]]; do [[ $1 == -o ]] && { out=$2; shift; }; shift; done
echo "session id: 11111111-2222-4333-8444-555555555555"
echo "working"
git commit --allow-empty -qm "feat: stub work" >/dev/null 2>&1 || true
[[ -n $out ]] && printf '결과: 완료\n' > "$out"
exit "${STUB_RC:-0}"
EOF
cat > "$t/stub/agy" <<'EOF'
#!/usr/bin/env bash
echo "agy 결과"
echo "agy log" >&2
exit "${STUB_RC:-0}"
EOF
chmod +x "$t/stub/"*

setup() {
    local name=$1 orch=$2
    local root="$t/$name"
    mkdir -p "$root/bin" "$root/home" "$root/proj/.runs"
    cp "$orch" "$root/bin/orch"
    chmod +x "$root/bin/orch"
    : > "$root/bin/winid.js"
    (cd "$root/proj" && git init -q && git config user.name test && git config user.email test@example.com && git commit --allow-empty -qm init)
    printf '# 지시\n\n일을 한다.\n' > "$root/proj/.runs/git.in.md"
    printf '# 조사\n\n찾아본다.\n' > "$root/proj/.runs/research.in.md"
}

orch_in() {
    local name=$1; shift
    local root="$t/$name" session=test-session
    [[ $1 != _exec && $1 != fail ]] || session=
    (cd "$root/proj" && HOME="$root/home" AGENT_SYNAPSE_HOME="${SYN_HOME:-$root/syn}" TERM_PROGRAM=ghostty \
        CLAUDE_CODE_SESSION_ID=$session STUB_TERMS="$root/terms" PATH="$t/stub:$root/bin:$PATH" \
        orch "$@" </dev/null)
}

rid_of() {
    jq -r "select(.kind == \"run_start\" and .role == \"$2\") | .run" "$t/$1/syn/journal/"*.jsonl | tail -n 1
}

flow() {
    local name=$1 log="$t/$1.out"
    {
        orch_in "$name" quota
        orch_in "$name" run "시험 작업" git codex
        local rid
        rid=$(rid_of "$name" git 2>/dev/null || true)
        orch_in "$name" _exec git codex ${rid:+"$rid"} || orch_in "$name" fail git ${rid:+"$rid"}
        echo 1 > "$t/$name/terms"
        orch_in "$name" run "시험 작업" research agy
        rid=$(rid_of "$name" research 2>/dev/null || true)
        STUB_RC=3 orch_in "$name" _exec research agy ${rid:+"$rid"} || orch_in "$name" fail research ${rid:+"$rid"}
        echo 0 > "$t/$name/terms"
        orch_in "$name" wait || true
        orch_in "$name" close
    } > "$log" 2>&1
}

setup hooked "$subject"
flow hooked
journal=("$t/hooked/syn/journal/"*.jsonl)
kinds=$(jq -r .kind "${journal[@]}" | paste -sd ' ' -)
check "events in order" '[[ "$kinds" == "quota job_open run_start exec_begin shot exec_end run_start exec_begin shot exec_end run_fail wait_done job_close" ]]'
check "every line is valid JSON under 4KB" '! jq -c . "${journal[@]}" | awk "length > 4096 { bad = 1 } END { exit !bad }"'
check "one job id for both runs" '[[ $(jq -r .job "${journal[@]}" | grep -v null | sort -u | wc -l | tr -d " ") == 1 ]]'
check "claude session on run_start, none in the pane" '[[ $(jq -r "select(.kind==\"run_start\") | .claude_session" "${journal[@]}" | sort -u) == test-session && $(jq -r "select(.kind==\"exec_end\") | .claude_session" "${journal[@]}" | sort -u) == null ]]'
check "run id is passed to the pane" '[[ $(jq -r "select(.kind==\"exec_end\") | .run" "${journal[@]}" | paste -sd " " -) == "$(jq -r "select(.kind==\"run_start\") | .run" "${journal[@]}" | paste -sd " " -)" ]]'
check "codex session id from the log" '[[ $(jq -r "select(.kind==\"exec_end\" and .role==\"git\") | .codex_session" "${journal[@]}") == 11111111-2222-4333-8444-555555555555 ]]'
check "exit codes recorded" '[[ $(jq -r "select(.kind==\"exec_end\") | .rc" "${journal[@]}" | paste -sd " " -) == "0 3" ]]'
check "git head moves when the worker commits" '[[ $(jq -r "select(.role==\"git\" and .git) | .git.head" "${journal[@]}" | sort -u | wc -l | tr -d " ") == 2 ]]'
archive=$(jq -r 'select(.kind=="run_start") | .archive' "${journal[@]}" | head -n 1)
check "archive keeps instruction, result, log and shot after close" '[[ -s $archive/git.1.in.md && -s $archive/git.1.out.md && -s $archive/git.1.log && -s $archive/research.1.in.md && -s $archive/research.1.log && $(ls "$archive/shots" | wc -l | tr -d " ") == 2 ]]'
check "close keeps failed files and records it" '[[ $(jq -r "select(.kind==\"job_close\") | .kept" "${journal[@]}") == true && -f $t/hooked/proj/.runs/research.fail && ! -f $t/hooked/proj/.runs/.job ]]'
check "private permissions" '[[ $(stat -f %Lp "$t/hooked/syn") == 700 && $(stat -f %Lp "${journal[0]}") == 600 ]]'

setup retry "$subject"
{
    orch_in retry run "재시도" git codex
    rid=$(rid_of retry git)
    STUB_RC=1 orch_in retry _exec git codex "$rid" || orch_in retry fail git "$rid"
    echo 1 > "$t/retry/terms"
    orch_in retry run "재시도" git codex
    rid=$(rid_of retry git)
    orch_in retry _exec git codex "$rid"
    echo 0 > "$t/retry/terms"
    orch_in retry close
} > "$t/retry.out" 2>&1
check "second attempt of a role gets attempt 2 in the same job" '[[ $(jq -r "select(.kind==\"run_start\") | .run" "$t/retry/syn/journal/"*.jsonl | sed "s/^[^.]*\.//" | paste -sd " " -) == "git.1 git.2" ]]'

setup off "$subject"
AGENT_SYNAPSE=0 flow off
check "AGENT_SYNAPSE=0 writes nothing" '[[ ! -e $t/off/syn ]]'

setup broken "$subject"
SYN_HOME=/dev/null/synapse flow broken
check "unwritable journal does not change exit codes" '[[ $(grep -c "정리 완료" "$t/broken.out") == 1 ]]'

normalize() { sed -E 's/[0-9]+/N/g; s#/(hooked|off|broken|base)/#/X/#g' "$1"; }
check "output with recording equals output without" 'diff <(normalize "$t/hooked.out") <(normalize "$t/off.out") >/dev/null'
check "output with a broken journal equals output without" 'diff <(normalize "$t/broken.out") <(normalize "$t/off.out") >/dev/null'
if [[ -n $baseline ]]; then
    setup base "$baseline"
    flow base
    check "output equals the baseline orch" 'diff <(normalize "$t/hooked.out") <(normalize "$t/base.out")'
fi

if (( fails )); then
    printf '\n%d failed. hooked flow output:\n' "$fails"
    cat "$t/hooked.out"
    exit 1
fi
printf 'all passed\n'
