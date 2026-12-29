#!/usr/bin/env sh
# Cross-platform POSIX (/bin/sh) E2E suite for Linux, WSL, and macOS (zero Copilot login required).
set -eu

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
REAL_UV="$(command -v uv || true)"

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)"
AGENT_CTL_RELEASE="$REPO_ROOT/agent-ctl/target/release"
TMP_ROOT="$REPO_ROOT/.agent-harness-posix-e2e-$$"
mkdir "$TMP_ROOT"

cleanup() {
  rm -rf "$TMP_ROOT"
}
trap cleanup EXIT INT TERM

fail() {
  echo "ASSERTION FAILED: $1" >&2
  exit 1
}


assert_opencode_permissions() {
  python3 - "$1/.opencode/opencode.json" "$3" <<'EOF' || fail "$2 has wrong OpenCode permission rules"
import json, sys
rules = json.load(open(sys.argv[1], encoding="utf-8"))["permission"]["bash"]
iac = sys.argv[2] == "true"
for p in ("*git push*", "*git -* push*", "*git fetch*", "*git reset*--hard*", "*gh pr create*", "*gh release create*", "*copier update*"):
    assert rules.get(p) == "ask", p
for p in ("*taskkill*/IM*", "*Stop-Process*-Name*", "pkill*", "killall*"):
    assert rules.get(p) == "deny", p
for p in ("*terraform destroy*", "*tofu destroy*"):
    assert rules.get(p) == ("deny" if iac else None), p
assert "*" not in rules, "must not override the user's default shell permission"
EOF
}

assert_codex_denied() {
  printf '%s' "$1" | python3 -c 'import json,sys; result=json.load(sys.stdin).get("hookSpecificOutput",{}); assert result.get("hookEventName") == "PreToolUse"; assert result.get("permissionDecision") == "deny"' \
    || fail "$2 did not return a nested Codex deny"
}

assert_codex_config() {
  profile="$1"
  label="$2"
  hooks_file="$profile/.codex/hooks.json"
  harness_file="$profile/.github/harness.toml"
  [ -f "$hooks_file" ] || fail "$label is missing .codex/hooks.json"
  [ -d "$profile/.agents/skills" ] || fail "$label is missing mirrored skills"
  python3 - "$hooks_file" "$harness_file" <<'PY'
import json, re, sys
from pathlib import Path
config = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
assert set(config) == {"hooks"}, "Codex config must use the hooks root schema"
hooks = config["hooks"]
assert "SessionStart" in hooks, "Codex config omitted SessionStart"
assert "PreToolUse" in hooks, "Codex config omitted PreToolUse"
session = hooks["SessionStart"][0]
assert "startup" in session["matcher"], "SessionStart matcher omitted startup"
assert session["hooks"][0]["type"] == "command"
assert session["hooks"][0]["command"] == "agent-ctl hook session-start --host codex"
pre_tool = next(item for item in hooks["PreToolUse"] if re.search(r"(^|\|)Bash(\||$)", item["matcher"]))
assert pre_tool["hooks"][0]["type"] == "command"
assert pre_tool["hooks"][0]["command"] == "agent-ctl hook pre-tool-use --host codex"
for path in sys.argv[1:]:
    assert not re.search(r"(?i)\b(model|provider)\b", Path(path).read_text(encoding="utf-8")), "template config leaked model/provider fields"
PY
  rules_file="$profile/.codex/rules/agent-ctl.rules"
  grep -Fq 'pattern = ["agent-ctl", "plan", ["claim", "release", "progress"]]' "$rules_file" \
    || fail "$label Codex rules must allow the claim commands"
  grep -Fq 'pattern = ["agent-ctl", "board", "serve"]' "$rules_file" \
    || fail "$label Codex rules must allow the local board"
  [ "$(grep -c 'prefix_rule(' "$rules_file")" = 2 ] || fail "$label Codex rules must contain two rules"
  cmp -s "$rules_file" "$REPO_ROOT/.codex/rules/agent-ctl.rules" \
    || fail "$label Codex rules differ from this repository's rules"
  diff -qr "$profile/.github/skills" "$profile/.agents/skills" >/dev/null 2>&1 \
    || fail "$label canonical and mirrored skill trees differ"
}

assert_push_rejected() {
  if push_output="$(git -C "$1" push push-test "$2" 2>&1)"; then
    fail "pre-push hook allowed $3"
  fi
  printf '%s\n' "$push_output" | grep -q 'Blocked push to' || fail "pre-push hook did not explain the rejection for $3"
}

run_copier() {
  sh "$REPO_ROOT/scripts/invoke-copier.sh" "$@"
}

test_python_checker_profile() {
  profile_name="$1"
  checker="$2"
  profile_dir="$TMP_ROOT/$profile_name"
  mkdir -p "$profile_dir"

  if [ "$checker" = "default" ]; then
    (cd "$profile_dir" && run_copier copy --trust --defaults \
      -d "project_name=$profile_name" \
      -d stack_python=true \
      "$TPL_REPO" .)
  else
    (cd "$profile_dir" && run_copier copy --trust --defaults \
      -d "project_name=$profile_name" \
      -d stack_python=true \
      -d "python_type_checker=$checker" \
      "$TPL_REPO" .)
  fi

  git -C "$profile_dir" init -q -b main
  git -C "$profile_dir" config user.name "E2E Runner"
  git -C "$profile_dir" config user.email "e2e@example.invalid"
  [ ! -e "$profile_dir/pyproject.toml" ] || fail "$profile_name unexpectedly generated pyproject.toml"
  [ ! -e "$profile_dir/uv.lock" ] || fail "$profile_name unexpectedly generated uv.lock"
  skill_file="$profile_dir/.github/skills/verify-python/SKILL.md"
  instructions_file="$profile_dir/.github/instructions/python.instructions.md"
  [ -f "$skill_file" ] || fail "$profile_name is missing verify-python skill"
  [ -f "$instructions_file" ] || fail "$profile_name is missing Python instructions"
  if grep -Fq '{%' "$skill_file" || grep -Fq '{%' "$instructions_file"; then
    fail "$profile_name contains unrendered Jinja in Python documentation"
  fi
  for python_doc in "$skill_file" "$instructions_file"; do
    for tach_command in 'tach check' 'tach check-external'; do
      grep -Fq "uv run --locked $tach_command" "$python_doc" || fail "$profile_name documentation omitted locked $tach_command"
    done
    if grep -Fq '`tach check' "$python_doc"; then fail "$profile_name documentation invokes global tach"; fi
  done

  case "$checker" in
    default)
      grep -q 'uv run --locked python -I -m mypy .' "$profile_dir/scripts/fast-gates.sh" || fail "default profile omitted mypy"
      grep -q 'uv run --locked python -I -m mypy .' "$skill_file" || fail "default skill omitted mypy"
      grep -q 'uv run --locked python -I -m mypy .' "$instructions_file" || fail "default instructions omitted mypy"
      if grep -q 'uv run --locked python -I -m ty check' "$profile_dir/scripts/fast-gates.sh"; then fail "default profile included ty"; fi
      if grep -q 'uv run --locked python -I -m ty check' "$skill_file" || grep -q 'uv run --locked python -I -m ty check' "$instructions_file"; then fail "default Python docs included ty"; fi
      ;;
    ty)
      grep -q 'uv run --locked python -I -m ty check' "$profile_dir/scripts/fast-gates.sh" || fail "ty profile omitted ty"
      grep -q 'uv run --locked python -I -m ty check' "$skill_file" || fail "ty skill omitted ty"
      grep -q 'uv run --locked python -I -m ty check' "$instructions_file" || fail "ty instructions omitted ty"
      if grep -q 'uv run --locked python -I -m mypy .' "$profile_dir/scripts/fast-gates.sh"; then fail "ty profile included mypy"; fi
      if grep -q 'uv run --locked python -I -m mypy .' "$skill_file" || grep -q 'uv run --locked python -I -m mypy .' "$instructions_file"; then fail "ty Python docs included mypy"; fi
      ;;
    both)
      grep -q 'uv run --locked python -I -m mypy .' "$profile_dir/scripts/fast-gates.sh" || fail "both profile omitted mypy"
      grep -q 'uv run --locked python -I -m ty check' "$profile_dir/scripts/fast-gates.sh" || fail "both profile omitted ty"
      grep -q 'uv run --locked python -I -m mypy .' "$skill_file" || fail "both skill omitted mypy"
      grep -q 'uv run --locked python -I -m ty check' "$skill_file" || fail "both skill omitted ty"
      grep -q 'uv run --locked python -I -m mypy .' "$instructions_file" || fail "both instructions omitted mypy"
      grep -q 'uv run --locked python -I -m ty check' "$instructions_file" || fail "both instructions omitted ty"
      ;;
  esac

  # This test fixture enables the gate; Copier itself must not emit project configuration.
  printf '[project]\n' > "$profile_dir/pyproject.toml"
  UV_LOG="$TMP_ROOT/python-checker.log"
  export UV_LOG
  UV_FAIL_MATCH=__never__
  export UV_FAIL_MATCH
  : > "$UV_LOG"
  if ! (cd "$profile_dir" && HOME="$FAKE_PY_HOME" PATH="$FAKE_PY_TOOLS:$PATH" sh ./scripts/fast-gates.sh >/dev/null 2>&1); then
    fail "$profile_name FastGates failed with successful fake checkers"
  fi
  for tach_command in 'tach check' 'tach check-external'; do
    grep -Fxq "run --locked $tach_command" "$UV_LOG" || fail "$profile_name did not execute locked $tach_command"
  done
  case "$checker" in
    default)
      grep -Fq 'run --locked python -I -m mypy .' "$UV_LOG" || fail "default profile did not execute mypy"
      if grep -Fq 'run --locked python -I -m ty check' "$UV_LOG"; then fail "default profile executed ty"; fi
      failures="python -I -m mypy ."
      ;;
    ty)
      grep -Fq 'run --locked python -I -m ty check' "$UV_LOG" || fail "ty profile did not execute ty"
      if grep -Fq 'run --locked python -I -m mypy .' "$UV_LOG"; then fail "ty profile executed mypy"; fi
      failures="python -I -m ty check"
      ;;
    both)
      grep -Fq 'run --locked python -I -m mypy .' "$UV_LOG" || fail "both profile did not execute mypy"
      grep -Fq 'run --locked python -I -m ty check' "$UV_LOG" || fail "both profile did not execute ty"
      failures="python -I -m mypy .|python -I -m ty check"
      ;;
  esac

  mv "$profile_dir/tach.toml" "$profile_dir/tach.toml.disabled"
  : > "$UV_LOG"
  if ! (cd "$profile_dir" && HOME="$FAKE_PY_HOME" PATH="$FAKE_PY_TOOLS:$PATH" sh ./scripts/fast-gates.sh >/dev/null 2>&1); then
    fail "$profile_name FastGates failed without tach.toml"
  fi
  if grep -Fq 'run --locked tach ' "$UV_LOG"; then fail "$profile_name ran tach without tach.toml"; fi
  mv "$profile_dir/tach.toml.disabled" "$profile_dir/tach.toml"

  failures="tach check|tach check-external|$failures"
  old_ifs="$IFS"
  IFS='|'
  for failure in $failures; do
    IFS="$old_ifs"
    : > "$UV_LOG"
    UV_FAIL_MATCH="$failure"
    export UV_FAIL_MATCH
    if (cd "$profile_dir" && HOME="$FAKE_PY_HOME" PATH="$FAKE_PY_TOOLS:$PATH" sh ./scripts/fast-gates.sh >/dev/null 2>&1); then
      fail "$profile_name hid failing checker '$failure'"
    fi
    grep -Fq "run --locked $failure" "$UV_LOG" || fail "$profile_name did not invoke failing checker '$failure'"
    if [ "$failure" = "tach check" ] && grep -Fxq 'run --locked tach check-external' "$UV_LOG"; then
      fail "$profile_name continued after tach check failed"
    fi
    if [ "$checker" = "both" ] && [ "$failure" = "python -I -m mypy ." ] \
      && grep -Fq 'run --locked python -I -m ty check' "$UV_LOG"; then
      fail "both continued after mypy failed"
    fi
    IFS='|'
  done
  IFS="$old_ifs"
}

if [ ! -x "$AGENT_CTL_RELEASE/agent-ctl" ]; then
  fail "build the worktree release binary with cargo build --locked --manifest-path agent-ctl/Cargo.toml --release before running this E2E suite"
fi
PATH="$AGENT_CTL_RELEASE:$PATH"
export PATH
[ "$(command -v agent-ctl)" = "$AGENT_CTL_RELEASE/agent-ctl" ] || fail "E2E did not resolve agent-ctl from the worktree release directory"

# Verify skill installer in an isolated HOME so test runs stay side-effect-free.
FAKE_HOME="$TMP_ROOT/home"
mkdir -p "$FAKE_HOME/.copilot"
mkdir -p "$FAKE_HOME/.claude"
HOME="$FAKE_HOME" SKIP_AGENT_CTL_BUILD=1 sh "$REPO_ROOT/scripts/install-harness.sh" >/dev/null
[ -f "$FAKE_HOME/.agents/skills/bootstrap-harness/SKILL.md" ] || fail "missing global bootstrap-harness skill"
[ -f "$FAKE_HOME/.agents/skills/task/SKILL.md" ] || fail "missing global task skill"
[ -f "$FAKE_HOME/.agents/skills/stitch-mockup-to-prd/SKILL.md" ] || fail "missing global stitch-mockup-to-prd skill"
[ -f "$FAKE_HOME/.agents/skills/prd-to-rfc/SKILL.md" ] || fail "missing global prd-to-rfc skill"
[ -f "$FAKE_HOME/.agents/skills/board/SKILL.md" ] || fail "missing global board skill"
[ -f "$FAKE_HOME/.agents/skills/qwen-svg/SKILL.md" ] || fail "missing global qwen-svg skill"
[ -f "$FAKE_HOME/.copilot/skills/bootstrap-harness/SKILL.md" ] || fail "missing mirrored .copilot skill"
[ -f "$FAKE_HOME/.claude/skills/bootstrap-harness/SKILL.md" ] || fail "missing mirrored .claude skill"

# 1. Stage git-tagged template source for copier copy + copier update.
TPL_REPO="$TMP_ROOT/template-src"
mkdir -p "$TPL_REPO"
cp "$REPO_ROOT/copier.yml" "$TPL_REPO/"
cp -R "$REPO_ROOT/template" "$TPL_REPO/template"

git -C "$TPL_REPO" init -q -b main
git -C "$TPL_REPO" config core.longpaths true
git -C "$TPL_REPO" config user.name "E2E Runner"
git -C "$TPL_REPO" config user.email "e2e@example.invalid"
git -C "$TPL_REPO" add .
git -C "$TPL_REPO" commit -q -m "chore: template v0.1.0"
git -C "$TPL_REPO" tag v0.1.0

# 2. Profile A: Kotlin Android + UI + Structural STE-UA (zero Python/Rust).
echo "==> [POSIX] Testing Profile A: Kotlin Android + UI + Structural STE-UA..."
PROF_A="$TMP_ROOT/kotlin-android-ui"
mkdir -p "$PROF_A"
git -C "$PROF_A" init -q -b feat/mobile
git -C "$PROF_A" config user.name "E2E Runner"
git -C "$PROF_A" config user.email "e2e@example.invalid"

(
  cd "$PROF_A"
  run_copier copy --trust --defaults \
    -d project_name=mobile-wallet \
    -d project_summary="Android Compose client." \
    -d agent_targets=all \
    -d workflow_mode=standard \
    -d chat_language=uk \
    -d docs_language=uk \
    -d use_sharded_roadmap=true \
    -d include_copilot_coauthor=true \
    -d include_agent_coauthors=true \
    -d stack_kotlin=android \
    -d kotlin_base_package=com.acme.wallet \
    -d stack_rust=false \
    -d stack_python=false \
    -d stack_iac=false \
    -d stack_ts=false \
    -d has_ui=true \
    "$TPL_REPO" .
)

[ -f "$PROF_A/.github/instructions/documentation.instructions.md" ] || fail "missing documentation.instructions.md"
grep -Fq 'Explain unfamiliar terms and acronyms on first use' "$PROF_A/AGENTS.md" || fail "Profile A missing chat readability guidance"
grep -Fq 'Explain unfamiliar terms and acronyms on first use' "$PROF_A/.github/instructions/documentation.instructions.md" || fail "Profile A missing documentation readability guidance"
grep -Fq 'Structural STE-UA' "$PROF_A/.github/instructions/documentation.instructions.md" || fail "Profile A missing Ukrainian structural guidance"
[ -f "$PROF_A/.github/instructions/kotlin.instructions.md" ] || fail "missing kotlin.instructions.md"
[ -f "$PROF_A/.githooks/commit-msg" ] || fail "missing commit-msg hook"
[ -f "$PROF_A/CLAUDE.md" ] || fail "missing CLAUDE.md for all agent targets"
[ -f "$PROF_A/.claude/settings.json" ] || fail "missing Claude Code settings"
[ -f "$PROF_A/.agent/rules/harness.md" ] || fail "missing Antigravity harness rule"
[ -f "$PROF_A/.opencode/opencode.json" ] || fail "missing OpenCode config for all agent targets"
grep -Fq '"skills": ["./.github/skills"]' "$PROF_A/.opencode/opencode.json" || fail "OpenCode config does not expose generated skills"
grep -Fq '"instructions": [".github/instructions/*.instructions.md"]' "$PROF_A/.opencode/opencode.json" || fail "OpenCode config does not expose scoped instructions"
assert_opencode_permissions "$PROF_A" "Profile A" false
[ ! -e "$PROF_A/.github/skills/learn-init" ] || fail "standard mode unexpectedly generated learning skills"
[ ! -e "$PROF_A/docs/learning" ] || fail "standard mode unexpectedly generated learning curricula"
[ ! -e "$PROF_A/docs/decisions.md" ] || fail "standard mode unexpectedly generated a decision journal"
[ ! -e "$PROF_A/.github/decision-sequence.toml" ] || fail "standard mode unexpectedly generated a decision sequence"
grep -q 'Planning Workflow (`standard` Mode)' "$PROF_A/AGENTS.md" || fail "standard workflow changed unexpectedly"
grep -Fq 'include_copilot_coauthor' "$PROF_A/AGENTS.md" || fail "Profile A should document the co-author setting"
grep -Fq 'include_agent_coauthors' "$PROF_A/AGENTS.md" || fail "Profile A should document the agent co-author setting"
grep -Fq 'Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>' "$PROF_A/AGENTS.md" || fail "Profile A should specify the exact co-author trailer"
grep -Fq 'If a setting is `false`, `.githooks/commit-msg` removes the matching agent trailers' "$PROF_A/AGENTS.md" || fail "Profile A should document commit-msg enforcement when disabled"
grep -Fq 'Use worktree-relative shell paths' "$PROF_A/AGENTS.md" || fail "generated instructions omit worktree-relative command paths"
grep -Fq 'Rebase only the feature branch onto the target branch' "$PROF_A/AGENTS.md" || fail "generated instructions omit feature rebasing"
grep -Fq 'Run the task checks and repository verification gates on the rebased feature branch' "$PROF_A/AGENTS.md" || fail "generated instructions omit post-rebase checks"
grep -Fq 'git merge --ff-only <feature-branch>' "$PROF_A/AGENTS.md" || fail "generated instructions omit fast-forward-only merging"
grep -Fq 'leave the worktree and branch intact' "$PROF_A/AGENTS.md" || fail "generated instructions omit active worktree protection"
grep -Fq 'git branch -d <feature-branch>' "$PROF_A/AGENTS.md" || fail "generated instructions omit safe branch cleanup"
grep -Fq 'include_copilot_coauthor = true' "$PROF_A/.github/harness.toml" || fail "Profile A should render the enabled co-author setting"
grep -Fq 'include_agent_coauthors = true' "$PROF_A/.github/harness.toml" || fail "Profile A should render the enabled agent co-author setting"
grep -Fq 'Never change paths to bypass an approval or access restriction' "$PROF_A/AGENTS.md" || fail "generated instructions omit permission boundaries"
if grep -q 'Learning Workflow' "$PROF_A/AGENTS.md"; then fail "standard workflow contains tutor instructions"; fi
grep -q '^@AGENTS.md$' "$PROF_A/CLAUDE.md" || fail "CLAUDE.md must import AGENTS.md"
grep -q 'agent-ctl hook pre-tool-use' "$PROF_A/.claude/settings.json" || fail "Claude settings must invoke the native pre-tool-use guardrail"
grep -q 'agent-ctl hook session-start --host claude' "$PROF_A/.claude/settings.json" || fail "Claude settings must inject startup context"
diff -qr "$PROF_A/.github/skills" "$PROF_A/.claude/skills" >/dev/null 2>&1 || fail "Claude skill copies differ from the canonical skills"
grep -Fq 'Let the pre-commit hook run the staged privacy scan' "$PROF_A/AGENTS.md" || fail "generated instructions must leave staged scans to the hook"
grep -q '^trigger: always_on$' "$PROF_A/.agent/rules/harness.md" || fail "Antigravity rule must declare its always_on trigger"
[ -f "$PROF_A/config/konsist/ArchitectureKonsistTest.kt" ] || fail "missing ArchitectureKonsistTest.kt"
[ ! -e "$PROF_A/tach.toml" ] || fail "unexpected tach.toml in Kotlin repo"
[ ! -e "$PROF_A/deny.toml" ] || fail "unexpected deny.toml in Kotlin repo"


# Codex host integration: all targets and Codex-only generation.
PROF_CODEX="$TMP_ROOT/codex-only"
mkdir -p "$PROF_CODEX"
git -C "$PROF_CODEX" init -q -b main
git -C "$PROF_CODEX" config user.name "E2E Runner"
git -C "$PROF_CODEX" config user.email "e2e@example.invalid"
git -C "$PROF_CODEX" config core.hooksPath "$TMP_ROOT/no-hooks"
(
  cd "$PROF_CODEX"
  run_copier copy --trust --defaults \
    -d project_name=codex-only \
    -d agent_targets=codex \
    "$TPL_REPO" .
)
assert_codex_config "$PROF_A" "all-target profile"
assert_codex_config "$PROF_CODEX" "Codex-only profile"

# Exercise real CLI payloads from the Codex-only generated project.
python3 - "$PROF_CODEX/.github/harness.toml" <<'PY'
from pathlib import Path
import sys
path = Path(sys.argv[1])
text = path.read_text(encoding="utf-8")
updated = text.replace("[guardrails]", "[guardrails]\ninteractive_approval = true", 1)
if updated == text:
    raise SystemExit("Codex fixture could not find [guardrails]")
path.write_text(updated, encoding="utf-8")
PY

malformed_payloads='not json
[]
{}
{"tool_name":"Bash"}
{"tool_name":"Bash","tool_input":{"command":42}}
{"tool_name":"Bash","tool_input":{"command":"git status","cmd":"git push origin main"}}'
while IFS= read -r payload; do
  decision="$(cd "$PROF_CODEX" && printf '%s' "$payload" | agent-ctl hook pre-tool-use --host codex)"
  assert_codex_denied "$decision" "Malformed Codex payload"
done <<EOF
$malformed_payloads
EOF

for tool_name in Bash exec_command functions.exec_command powershell pwsh sh cmd terminal shell run_in_terminal; do
  for command_key in command cmd; do
    payload="$(printf '{"tool_name":"%s","tool_input":{"%s":"git push origin main"}}' "$tool_name" "$command_key")"
    decision="$(cd "$PROF_CODEX" && printf '%s' "$payload" | agent-ctl hook pre-tool-use --host codex)"
    assert_codex_denied "$decision" "Codex shell alias $tool_name/$command_key"
  done
done

CODEX_ASK="$(cd "$PROF_CODEX" && printf '%s' '{"tool_name":"Bash","tool_input":{"command":"copier update --trust --defaults"}}' | agent-ctl hook pre-tool-use --host codex)"
assert_codex_denied "$CODEX_ASK" "Codex approval policy"
printf '%s' "$CODEX_ASK" | python3 -c 'import json,sys; reason=json.load(sys.stdin)["hookSpecificOutput"]["permissionDecisionReason"]; assert "does not support ask" in reason' \
  || fail "Codex approval policy did not explain the deny mapping"
COPILOT_ASK="$(cd "$PROF_CODEX" && printf '%s' '{"toolName":"bash","toolArgs":{"command":"copier update --trust --defaults"}}' | agent-ctl hook pre-tool-use --host copilot)"
printf '%s' "$COPILOT_ASK" | python3 -c 'import json,sys; result=json.load(sys.stdin); assert result.get("permissionDecision") == "ask"; assert "hookSpecificOutput" not in result' \
  || fail "Copilot approval policy did not preserve the top-level ask"

# Resolve SessionStart from a nested directory in a linked worktree.
git -C "$PROF_CODEX" add .
git -C "$PROF_CODEX" commit -q -m "chore: create Codex fixture"
CODEX_WORKTREE="$TMP_ROOT/codex-only-linked"
git -C "$PROF_CODEX" worktree add -q -b e2e/codex-linked "$CODEX_WORKTREE" HEAD
CODEX_NESTED="$CODEX_WORKTREE/src/nested"
mkdir -p "$CODEX_NESTED"
CODEX_SESSION="$(cd "$CODEX_NESTED" && agent-ctl hook session-start --host codex)"
printf '%s' "$CODEX_SESSION" | python3 -c 'import json,sys; out=json.load(sys.stdin); specific=out["hookSpecificOutput"]; assert specific.get("hookEventName") == "SessionStart"; context=specific.get("additionalContext",""); assert "[codex-only session-start]" in context; assert "branch=e2e/codex-linked | linked_worktree=true" in context' \
  || fail "nested worktree SessionStart output or root resolution failed"


# Simulate cloned/generated non-executable hooks (0644) and verify session-start + fast-gates.sh auto-heal +x!
chmod 0644 "$PROF_A/.githooks/commit-msg" "$PROF_A/.githooks/pre-commit" "$PROF_A/.githooks/pre-push" "$PROF_A/.githooks/post-merge" "$PROF_A/scripts/fast-gates.sh"
SESSION_JSON="$(cd "$PROF_A" && agent-ctl hook session-start)"
echo "$SESSION_JSON" | grep -q '"additionalContext"' || fail "session-start did not emit additionalContext JSON"
[ -x "$PROF_A/.githooks/pre-commit" ] || fail "agent-ctl session-start did not auto-heal +x on .githooks/pre-commit"
[ -x "$PROF_A/.githooks/commit-msg" ] || fail "agent-ctl session-start did not auto-heal +x on .githooks/commit-msg"
[ -x "$PROF_A/.githooks/pre-push" ] || fail "agent-ctl session-start did not auto-heal +x on .githooks/pre-push"
[ -x "$PROF_A/scripts/fast-gates.sh" ] || fail "agent-ctl session-start did not auto-heal +x on scripts/fast-gates.sh"

(cd "$PROF_A" && ./scripts/fast-gates.sh)

# Test native UI Acceptance Bench on POSIX without PowerShell.
TINY_PNG_B64="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
python3 -c "import base64,sys; open(sys.argv[1],'wb').write(base64.b64decode('$TINY_PNG_B64'))" "$TMP_ROOT/ref.png" 2>/dev/null \
  || printf '\211PNG\r\n\032\n' > "$TMP_ROOT/ref.png"
cp "$TMP_ROOT/ref.png" "$TMP_ROOT/cand.png"
(
  cd "$PROF_A"
  ./scripts/new-ui-acceptance-bench.sh \
    --reference "$TMP_ROOT/ref.png" \
    --candidate "$TMP_ROOT/cand.png" \
    --out "$TMP_ROOT/bench.html" \
    --title "POSIX Bench"
)
grep -q "data:image/png;base64," "$TMP_ROOT/bench.html" || fail "POSIX UI bench missing base64 PNG URI"

# Verify pre-commit hook normalizes CRLF -> LF and syncs roadmap on `git commit`.
printf -- '---\r\nid: T-002\r\ntitle: Compose Card\r\npriority: P0\r\nstatus: in_progress\r\ndepends_on: [T-001]\r\nupdated: 2026-11-28\r\nsummary: Test POSIX pre-commit\r\n---\r\n' > "$PROF_A/docs/tasks/T-002.md"
AT_SIGN="$(printf '\100')"
COPILOT_TRAILER="Co-authored-by: Copilot <223556219+Copilot${AT_SIGN}users.noreply.github.com>"
CLAUDE_TRAILER="Co-Authored-By: Claude Model 1.2 <noreply${AT_SIGN}anthropic.com>"
CODEX_TRAILER="Co-authored-by: Codex <noreply${AT_SIGN}openai.com>"
OTHER_TRAILER="Co-authored-by: Other Person <other${AT_SIGN}example.invalid>"
git -C "$PROF_A" add .
git -C "$PROF_A" commit -q -m "feat: add T-002" -m "$COPILOT_TRAILER" -m "$CLAUDE_TRAILER"
ENABLED_COMMIT_MSG="$(git -C "$PROF_A" log -1 --format=%B)"
printf '%s\n' "$ENABLED_COMMIT_MSG" | grep -Fq "$COPILOT_TRAILER" || fail "commit-msg hook removed the Copilot trailer when enabled"
printf '%s\n' "$ENABLED_COMMIT_MSG" | grep -Fq "$CLAUDE_TRAILER" || fail "commit-msg hook removed the Claude trailer when enabled"
grep -q '\[`T-002`\](./tasks/T-002.md)' "$PROF_A/docs/roadmap.md" || fail "POSIX pre-commit did not sync T-002"
if LC_ALL=C grep -q "$(printf '\r')" "$PROF_A/docs/tasks/T-002.md"; then
  fail "POSIX pre-commit left CR bytes in T-002.md"
fi

awk '
  $0 == "include_copilot_coauthor = true" { print "include_copilot_coauthor = false"; found++; next }
  $0 == "include_agent_coauthors = true" { print "include_agent_coauthors = false"; found++; next }
  { print }
  END { if (found != 2) exit 1 }
' "$PROF_A/.github/harness.toml" > "$TMP_ROOT/harness.toml" || fail "could not disable the co-author settings for the hook test"
mv "$TMP_ROOT/harness.toml" "$PROF_A/.github/harness.toml"
printf 'commit-msg hook test\n' > "$PROF_A/docs/commit-msg-hook-test.txt"
git -C "$PROF_A" add .github/harness.toml docs/commit-msg-hook-test.txt
git -C "$PROF_A" commit -q \
  -m "test: strip disabled agent trailers" \
  -m "$COPILOT_TRAILER" \
  -m "$CLAUDE_TRAILER" \
  -m "$CODEX_TRAILER" \
  -m "$OTHER_TRAILER"
DISABLED_COMMIT_MSG="$(git -C "$PROF_A" log -1 --format=%B)"
if printf '%s\n' "$DISABLED_COMMIT_MSG" | grep -Fq "$COPILOT_TRAILER"; then
  fail "commit-msg hook kept the Copilot trailer when disabled"
fi
if printf '%s\n' "$DISABLED_COMMIT_MSG" | grep -Fq -e "$CLAUDE_TRAILER" -e "$CODEX_TRAILER"; then
  fail "commit-msg hook kept an agent trailer when disabled"
fi
printf '%s\n' "$DISABLED_COMMIT_MSG" | grep -Fq "$OTHER_TRAILER" || fail "commit-msg hook removed a different co-author trailer"

# Verify pre-push allows only the configured local and remote branch refs.
PUSH_REMOTE="$TMP_ROOT/push-allowlist.git"
git init --bare -q "$PUSH_REMOTE"
git -C "$PROF_A" remote add push-test "$PUSH_REMOTE"
git -C "$PROF_A" branch main
git -C "$PROF_A" branch feature/hook-test
git -C "$PROF_A" branch bug/hook-test
git -C "$PROF_A" branch hotfix/hook-test
git -C "$PROF_A" push push-test main:refs/heads/main
git -C "$PROF_A" push push-test feature/hook-test:refs/heads/feature/hook-test
git -C "$PROF_A" push push-test bug/hook-test:refs/heads/bug/hook-test
git -C "$PROF_A" push push-test hotfix/hook-test:refs/heads/hotfix/hook-test

assert_push_rejected "$PROF_A" "main:refs/heads/other" "a disallowed destination ref"
assert_push_rejected "$PROF_A" "feat/mobile:refs/heads/feature/disallowed-source" "a disallowed source ref"
git -C "$PROF_A" update-ref refs/agents/pre-push-test HEAD
assert_push_rejected "$PROF_A" "refs/agents/pre-push-test:refs/heads/feature/agent-alias" "an agent checkpoint ref"
assert_push_rejected "$PROF_A" ":refs/heads/main" "a branch deletion"
git -C "$PROF_A" tag v0.6.0
assert_push_rejected "$PROF_A" "refs/tags/v0.6.0:refs/tags/v0.6.0" "a tag without explicit approval"
AGENT_APPROVED_GIT_TAG_PUSH=refs/tags/v0.6.0 git -C "$PROF_A" push push-test refs/tags/v0.6.0:refs/tags/v0.6.0
AGENT_APPROVED_GIT_TAG_PUSH=refs/tags/v0.6.0 assert_push_rejected "$PROF_A" ":refs/tags/v0.6.0" "a tag deletion even with approval"
git -C "$PROF_A" tag pre-push-test
assert_push_rejected "$PROF_A" "refs/tags/pre-push-test:refs/tags/pre-push-test" "a tag push"
AGENT_APPROVED_GIT_TAG_PUSH=refs/tags/v0.6.0 assert_push_rejected "$PROF_A" "refs/tags/pre-push-test:refs/tags/pre-push-test" "a mismatched tag approval"

# 3. Profile B: Rust + IaC + pre-tool-use guardrails + copier update.
echo "==> [POSIX] Testing Profile B: Rust + IaC + guardrails + copier update..."
PROF_B="$TMP_ROOT/rust-iac"
mkdir -p "$PROF_B"
git -C "$PROF_B" init -q -b feat/infra
git -C "$PROF_B" config user.name "E2E Runner"
git -C "$PROF_B" config user.email "e2e@example.invalid"

(
  cd "$PROF_B"
  run_copier copy --trust --defaults \
    -d project_name=edge-gateway \
    -d project_summary="Rust and Terraform infra." \
    -d stack_kotlin=none \
    -d stack_rust=true \
    -d stack_iac=true \
    "$TPL_REPO" .
)

[ ! -e "$PROF_B/.codex/hooks.json" ] || fail "default non-Codex profile unexpectedly generated Codex hooks"
[ ! -e "$PROF_B/.agents/skills" ] || fail "default non-Codex profile unexpectedly generated Codex skills"
grep -Fq 'include_copilot_coauthor = false' "$PROF_B/.github/harness.toml" || fail "Profile B should default the co-author setting to disabled"
grep -Fq 'include_agent_coauthors = false' "$PROF_B/.github/harness.toml" || fail "Profile B should default the agent co-author setting to disabled"
[ -f "$PROF_B/.github/instructions/documentation.instructions.md" ] || fail "Profile B missing English documentation guidance"
grep -Fq 'Explain unfamiliar terms and acronyms on first use' "$PROF_B/AGENTS.md" || fail "Profile B missing chat readability guidance"
grep -Fq 'Explain unfamiliar terms and acronyms on first use' "$PROF_B/.github/instructions/documentation.instructions.md" || fail "Profile B missing English documentation readability guidance"
grep -Fq 'Structural Technical Prose (`en`)' "$PROF_B/.github/instructions/documentation.instructions.md" || fail "Profile B missing English structural guidance"
[ -f "$PROF_B/.githooks/commit-msg" ] || fail "Profile B missing commit-msg hook"
[ ! -e "$PROF_B/CLAUDE.md" ] || fail "unexpected CLAUDE.md for default agent target"
[ ! -e "$PROF_B/.claude/settings.json" ] && [ ! -e "$PROF_B/.claude/skills" ] || fail "unexpected Claude settings or skills for default agent target"
[ ! -e "$PROF_B/.codex" ] || fail "unexpected Codex hooks or rules for default agent target"
[ ! -e "$PROF_B/.agent/rules/harness.md" ] || fail "unexpected Antigravity rule for default agent target"
[ ! -e "$PROF_B/.opencode/opencode.json" ] || fail "unexpected OpenCode config for default agent target"
[ -f "$PROF_B/.github/skills/task/SKILL.md" ] || fail "missing task/SKILL.md in default lite mode"
[ -f "$PROF_B/docs/decisions.md" ] || fail "missing docs/decisions.md in default lite mode"
[ -f "$PROF_B/.github/decision-sequence.toml" ] || fail "missing lite decision sequence"
[ ! -e "$PROF_B/.github/skills/learn-init" ] || fail "lite mode unexpectedly generated learning skills"
[ ! -e "$PROF_B/docs/learning" ] || fail "lite mode unexpectedly generated learning curricula"
grep -q 'Planning Workflow (`lite` Mode)' "$PROF_B/AGENTS.md" || fail "lite workflow changed unexpectedly"
grep -q '.github/skills/task/SKILL.md' "$PROF_B/AGENTS.md" || fail "lite workflow lost its task skill"
if grep -q 'Learning Workflow' "$PROF_B/AGENTS.md"; then fail "lite workflow contains tutor instructions"; fi
[ -f "$PROF_B/docs/QUICKSTART-AGENT.md" ] || fail "missing docs/QUICKSTART-AGENT.md starter walkthrough"
[ ! -e "$PROF_B/.github/skills/prd-to-rfc" ] || fail "unexpected prd-to-rfc skill in default lite mode"
python3 -c 'from pathlib import Path; import re,sys; p=Path(sys.argv[1]); b=p.read_bytes(); t=b.decode("utf-8"); rows=[line for line in t.splitlines() if re.match(r"^\| D-\d{3} \|", line)]; ids=[re.search(r"D-\d{3}", line).group() for line in rows]; assert "| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |" in t; assert ids == ["D-001","D-002","D-003"], ids; assert len(ids) == len(set(ids)); assert all("| proposed |" in row and "| — |" in row and "Example:" in row for row in rows); assert b"\r" not in b and not b.startswith(bytes((239,187,191))); assert "next_id = 4" in Path(sys.argv[2]).read_text(encoding="utf-8").strip()' \
  "$PROF_B/docs/decisions.md" "$PROF_B/.github/decision-sequence.toml" || fail "lite decision journal IDs, proposals, counter, or encoding are invalid"
(cd "$PROF_B" && agent-ctl decision validate) || fail "generated lite journal failed decision validation"
grep -q "cargo-deny" "$PROF_B/docs/decisions.md" || fail "docs/decisions.md missing stack-tailored Rust starter row"

PROF_LITE_NO_LOG="$TMP_ROOT/lite-no-decision-log"
(
  cd "$TMP_ROOT"
  run_copier copy --trust --defaults \
    -d project_name=lite-no-decision-log \
    -d include_decision_log=false \
    "$TPL_REPO" "$PROF_LITE_NO_LOG"
)
[ ! -e "$PROF_LITE_NO_LOG/docs/decisions.md" ] || fail "lite opt-out unexpectedly generated docs/decisions.md"
[ ! -e "$PROF_LITE_NO_LOG/.github/decision-sequence.toml" ] || fail "lite opt-out unexpectedly generated a decision sequence"
for instruction in "$PROF_LITE_NO_LOG/AGENTS.md" "$PROF_LITE_NO_LOG/.github/skills/task/SKILL.md" "$PROF_LITE_NO_LOG/docs/QUICKSTART-AGENT.md"; do
  if grep -Fq "docs/decisions.md" "$instruction"; then fail "lite opt-out instruction references docs/decisions.md in $instruction"; fi
done
git -C "$PROF_LITE_NO_LOG" init -b main >/dev/null
git -C "$PROF_LITE_NO_LOG" config user.name "E2E Runner"
git -C "$PROF_LITE_NO_LOG" config user.email "e2e@example.invalid"
git -C "$PROF_LITE_NO_LOG" add .
git -C "$PROF_LITE_NO_LOG" commit -q -m "chore: opt-out fixture"

PROF_LITE_NO_STARTERS="$TMP_ROOT/lite-no-starter-rows"
(
  cd "$TMP_ROOT"
  run_copier copy --trust --defaults \
    -d project_name=lite-no-starter-rows \
    -d include_starter_examples=false \
    "$TPL_REPO" "$PROF_LITE_NO_STARTERS"
)
python3 -c 'from pathlib import Path; import re,sys; t=Path(sys.argv[1]).read_text(encoding="utf-8"); assert "| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |" in t; assert not re.search(r"^\| D-\d{3} \|", t, re.M); assert Path(sys.argv[2]).read_text(encoding="utf-8").strip()=="next_id = 1"' \
  "$PROF_LITE_NO_STARTERS/docs/decisions.md" "$PROF_LITE_NO_STARTERS/.github/decision-sequence.toml" || fail "lite journal without starter examples must have no rows and next_id = 1"
git -C "$PROF_LITE_NO_STARTERS" init -b main >/dev/null
(cd "$PROF_LITE_NO_STARTERS" && agent-ctl decision add --title "First decision" --rationale "Test the generated journal" --rejected "No journal" --status proposed && agent-ctl decision validate) || fail "decision add or validate failed for an empty generated journal"

(cd "$PROF_B" && agent-ctl plan new "Add rate limiter" --priority P1 --sync >/dev/null)
[ -f "$PROF_B/docs/tasks/T-002.md" ] || fail "agent-ctl plan new did not create T-002.md"
grep -q '\[`T-002`\](./tasks/T-002.md)' "$PROF_B/docs/roadmap.md" || fail "agent-ctl plan new --sync did not update roadmap.md"

# Non-Python profiles must not include the Python-only type-checker option.
for check_file in \
  "$PROF_B/AGENTS.md" \
  "$PROF_B/scripts/Invoke-FastGates.ps1" \
  "$PROF_B/scripts/fast-gates.sh" \
  "$PROF_B/.githooks/pre-commit" \
  "$PROF_B/.githooks/pre-push" \
  "$PROF_B/.ignore" \
  "$PROF_B/.editorconfig" \
  "$PROF_B/.copier-answers.yml"; do
  if grep -q 'ty check' "$check_file" || grep -q 'python_type_checker' "$check_file"; then
    fail "non-Python profile leaked the Python-only type-checker option: $check_file"
  fi
done

# OpenCode-only profile: verify the client config is generated without other client-specific files.
PROF_OPENCODE="$TMP_ROOT/opencode-only"
mkdir -p "$PROF_OPENCODE"
(
  cd "$PROF_OPENCODE"
  run_copier copy --trust --defaults \
    -d project_name=opencode-only \
    -d agent_targets=opencode \
    "$TPL_REPO" .
)
[ -f "$PROF_OPENCODE/.opencode/opencode.json" ] || fail "OpenCode-only profile is missing OpenCode config"
grep -Fq '"skills": ["./.github/skills"]' "$PROF_OPENCODE/.opencode/opencode.json" || fail "OpenCode-only config does not expose generated skills"
grep -Fq '"instructions": [".github/instructions/*.instructions.md"]' "$PROF_OPENCODE/.opencode/opencode.json" || fail "OpenCode-only config does not expose scoped instructions"
[ ! -e "$PROF_OPENCODE/.codex" ] || fail "OpenCode-only profile unexpectedly generated Codex hooks or rules"
[ ! -e "$PROF_OPENCODE/.claude/settings.json" ] && [ ! -e "$PROF_OPENCODE/.claude/skills" ] || fail "OpenCode-only profile unexpectedly generated Claude settings or skills"
assert_opencode_permissions "$PROF_OPENCODE" "OpenCode-only profile" false
diff -qr "$PROF_OPENCODE/.github/skills" "$PROF_OPENCODE/.agents/skills" >/dev/null 2>&1 \
  || fail "OpenCode-only skill copies differ from canonical skills"
PROF_OPENCODE_IAC="$TMP_ROOT/opencode-iac"
mkdir -p "$PROF_OPENCODE_IAC"
(
  cd "$PROF_OPENCODE_IAC"
  run_copier copy --trust --defaults \
    -d project_name=opencode-iac \
    -d agent_targets=opencode \
    -d stack_iac=true \
    "$TPL_REPO" .
)
assert_opencode_permissions "$PROF_OPENCODE_IAC" "OpenCode IaC profile" true
[ ! -e "$PROF_OPENCODE/CLAUDE.md" ] || fail "OpenCode-only profile unexpectedly generated CLAUDE.md"
[ ! -e "$PROF_OPENCODE/.agent/rules/harness.md" ] || fail "OpenCode-only profile unexpectedly generated Antigravity rule"

# 4. Python checker selection, strict failure propagation, and pack isolation.
echo "==> [POSIX] Testing Python type-checker profiles (default, ty, both)..."
FAKE_PY_HOME="$TMP_ROOT/fake-python-home"
FAKE_PY_TOOLS="$FAKE_PY_HOME/.cargo/bin"
mkdir -p "$FAKE_PY_TOOLS"
cat > "$FAKE_PY_TOOLS/uv" <<'EOF'
#!/usr/bin/env sh
printf '%s\n' "$*" >> "$UV_LOG"
case "$*" in
  *"$UV_FAIL_MATCH"*) [ "$UV_FAIL_MATCH" = "__never__" ] || exit 23 ;;
esac
exit 0
EOF
chmod +x "$FAKE_PY_TOOLS/uv"
test_python_checker_profile python-default default
test_python_checker_profile python-ty ty
test_python_checker_profile python-both both

# A PATH-only checker must not satisfy Python module execution in uv's project environment.
[ -n "$REAL_UV" ] || fail "uv is required for the PATH-only checker regression"
PATH_ONLY_ROOT="$TMP_ROOT/python-path-only"
PATH_ONLY_BIN="$PATH_ONLY_ROOT/bin"
mkdir -p "$PATH_ONLY_BIN" "$PATH_ONLY_ROOT/cache"
cat > "$PATH_ONLY_ROOT/pyproject.toml" <<'EOF'
[project]
name = "checker-path-only-probe"
version = "0.1.0"
requires-python = ">=3.9"
dependencies = []

[tool.uv]
package = false
EOF
cat > "$PATH_ONLY_BIN/mypy" <<'EOF'
#!/usr/bin/env sh
printf 'mypy\n' >> "$PATH_ONLY_LOG"
exit 0
EOF
cat > "$PATH_ONLY_BIN/ty" <<'EOF'
#!/usr/bin/env sh
printf 'ty\n' >> "$PATH_ONLY_LOG"
exit 0
EOF
chmod +x "$PATH_ONLY_BIN/mypy" "$PATH_ONLY_BIN/ty"
PATH_ONLY_LOG="$PATH_ONLY_ROOT/invoked.log"
export PATH_ONLY_LOG
: > "$PATH_ONLY_LOG"
(
  cd "$PATH_ONLY_ROOT"
  UV_CACHE_DIR="$PATH_ONLY_ROOT/cache" UV_PROJECT_ENVIRONMENT="$PATH_ONLY_ROOT/.venv" "$REAL_UV" lock --offline
  UV_CACHE_DIR="$PATH_ONLY_ROOT/cache" UV_PROJECT_ENVIRONMENT="$PATH_ONLY_ROOT/.venv" "$REAL_UV" run --locked --offline python -I -c "print('ok')" >/dev/null
)
for checker in mypy ty; do
  : > "$PATH_ONLY_LOG"
  if ! (PATH="$PATH_ONLY_BIN:$PATH" command -v "$checker" >/dev/null 2>&1); then
    fail "PATH-only $checker fixture was not on PATH"
  fi
  if (cd "$PATH_ONLY_ROOT" && PATH="$PATH_ONLY_BIN:$PATH" UV_CACHE_DIR="$PATH_ONLY_ROOT/cache" UV_PROJECT_ENVIRONMENT="$PATH_ONLY_ROOT/.venv" "$REAL_UV" run --locked --offline python -I -m "$checker" --version >/dev/null 2>&1); then
    fail "PATH-only $checker incorrectly satisfied Python module execution"
  fi
  [ ! -s "$PATH_ONLY_LOG" ] || fail "Python module execution invoked PATH-only $checker"
done
unset PATH_ONLY_LOG
unset UV_LOG UV_FAIL_MATCH

# 5. Learn mode with every beginner track enabled.
echo "==> [POSIX] Testing Learn mode and selected curricula..."
PROF_LEARN="$TMP_ROOT/learning-tracks"
mkdir -p "$PROF_LEARN"
git -C "$PROF_LEARN" init -q -b main
git -C "$PROF_LEARN" config user.name "E2E Runner"
git -C "$PROF_LEARN" config user.email "e2e@example.invalid"
(
  cd "$PROF_LEARN"
  run_copier copy --trust --defaults \
    -d project_name=learning-tracks \
    -d workflow_mode=learn \
    -d docs_language=uk \
    -d learn_git=true \
    -d learn_docker=true \
    -d learn_c=true \
    -d learn_python=true \
    -d learn_rust=true \
    -d learn_zig=true \
    -d use_sharded_roadmap=true \
    "$TPL_REPO" .
)
for rel in \
  ".github/skills/learn-init/SKILL.md" \
  ".github/skills/lab/SKILL.md" \
  ".github/skills/hint/SKILL.md" \
  ".github/skills/check/SKILL.md" \
  "docs/learning/README.md" \
  "docs/decisions.md" \
  "docs/QUICKSTART-AGENT.md"; do
  [ -f "$PROF_LEARN/$rel" ] || fail "Learn profile missing expected file: $rel"
done
for topic in "## Git:" "## Docker:" "## C:" "## Python:" "## Rust:" "## Zig:"; do
  grep -q "$topic" "$PROF_LEARN/docs/learning/README.md" || fail "Learn curriculum missing track $topic"
done
grep -q "Learning Workflow" "$PROF_LEARN/AGENTS.md" || fail "Learn profile missing tutor instructions"
grep -q "Fast Preflight Gates" "$PROF_LEARN/AGENTS.md" || fail "Learn profile missing shared fast-gate instructions"
[ ! -e "$PROF_LEARN/.github/decision-sequence.toml" ] || fail "Learn mode unexpectedly generated the lite decision sequence"
grep -q '| Дата | Рішення |' "$PROF_LEARN/docs/decisions.md" || fail "Learn mode decision journal changed from its existing format"
chmod 0644 "$PROF_LEARN/scripts/fast-gates.sh"
(cd "$PROF_LEARN" && sh ./scripts/fast-gates.sh)

# 5. Verify Learn mode generates only explicitly selected courses.
PROF_LEARN_PY="$TMP_ROOT/learning-python-zig"
(
  cd "$TMP_ROOT"
  run_copier copy --trust --defaults \
    -d project_name=learning-python-zig \
    -d workflow_mode=learn \
    -d docs_language=uk \
    -d learn_python=true \
    -d learn_zig=true \
    "$TPL_REPO" "$PROF_LEARN_PY"
)
for topic in "## Python:" "## Zig:"; do
  grep -q "^$topic" "$PROF_LEARN_PY/docs/learning/README.md" || fail "Python+Zig Learn profile is missing track $topic"
done
for topic in "## Git:" "## Docker:" "## C:" "## Rust:"; do
  if grep -q "$topic" "$PROF_LEARN_PY/docs/learning/README.md"; then
    fail "Python+Zig Learn profile unexpectedly contains $topic"
  fi
done

# 6. A legacy project without a roadmap gets actionable guidance.
PROF_LEARN_NO_ROADMAP="$TMP_ROOT/learning-no-roadmap"
(
  cd "$TMP_ROOT"
  run_copier copy --trust --defaults \
    -d project_name=learning-no-roadmap \
    -d workflow_mode=learn \
    -d use_sharded_roadmap=false \
    -d learn_git=true \
    "$TPL_REPO" "$PROF_LEARN_NO_ROADMAP"
)
[ ! -e "$PROF_LEARN_NO_ROADMAP/docs/roadmap.md" ] || fail "Learn profile without roadmap unexpectedly generated roadmap files"
grep -q 'copier update -d use_sharded_roadmap=true' "$PROF_LEARN_NO_ROADMAP/.github/skills/learn-init/SKILL.md" \
  || fail "Learn profile without roadmap lacks actionable recovery guidance"

# 7. Verify comma-separated targets select Claude without Antigravity.
PROF_C="$TMP_ROOT/claude-targets"
mkdir -p "$PROF_C"
(
  cd "$PROF_C"
  run_copier copy --trust --defaults \
    -d project_name=claude-targets \
    -d 'agent_targets= ALL, github ' \
    "$TPL_REPO" .
)
[ -f "$PROF_C/CLAUDE.md" ] || fail "normalized all target did not generate CLAUDE.md"
[ -f "$PROF_C/.agent/rules/harness.md" ] || fail "normalized all target did not generate Antigravity rules"

DENY_TF="$(cd "$PROF_B" && printf '%s' '{"toolName":"bash","toolArgs":{"command":"sudo /usr/bin/terraform destroy"}}' | agent-ctl hook pre-tool-use)"
echo "$DENY_TF" | grep -q '"permissionDecision":"deny"' || fail "failed to block sudo /usr/bin/terraform destroy"

DENY_PKILL="$(cd "$PROF_B" && printf '%s' '{"toolName":"bash","toolArgs":{"command":"pkill cargo"}}' | agent-ctl hook pre-tool-use)"
echo "$DENY_PKILL" | grep -q '"permissionDecision":"deny"' || fail "failed to block pkill"

printf '\n## Local POSIX Note\n- Custom gateway port 9443.\n' >> "$PROF_B/AGENTS.md"
printf '%s\n' \
  '# Architecture & Technical Decisions — edge-gateway' \
  '' \
  '| Date | Decision | Rationale | Rejected Alternative |' \
  '|---|---|---|---|' \
  '| 2025-03-04 | Existing local decision | Preserve this local decision during update | Replace it without review |' \
  > "$PROF_B/docs/decisions.md"
printf 'next_id = 41\n' > "$PROF_B/.github/decision-sequence.toml"
chmod 0644 "$PROF_B/scripts/fast-gates.sh"
(cd "$PROF_B" && sh ./scripts/fast-gates.sh)
git -C "$PROF_B" add .
git -C "$PROF_B" commit -q -m "chore: bootstrap Prof B"

printf '\n- Enforce remote state locking.\n' >> "$TPL_REPO/template/.github/instructions/{% if stack_iac %}iac.instructions.md{% endif %}"
git -C "$TPL_REPO" add .
git -C "$TPL_REPO" commit -q -m "feat: template v0.2.0"
git -C "$TPL_REPO" tag v0.2.0

(cd "$PROF_B" && run_copier update --trust --defaults -d include_decision_log=false)
grep -q "Enforce remote state locking." "$PROF_B/.github/instructions/iac.instructions.md" || fail "copier update missed v0.2.0 change"
grep -q "Custom gateway port 9443." "$PROF_B/AGENTS.md" || fail "copier update lost local AGENTS.md note"
grep -Fq '| 2025-03-04 | Existing local decision | Preserve this local decision during update | Replace it without review |' "$PROF_B/docs/decisions.md" || fail "Copier update changed or removed the existing decision journal when opting out"
grep -Fxq 'next_id = 41' "$PROF_B/.github/decision-sequence.toml" || fail "Copier update changed or removed the existing decision sequence when opting out"
for instruction in "$PROF_B/AGENTS.md" "$PROF_B/.github/skills/task/SKILL.md" "$PROF_B/docs/QUICKSTART-AGENT.md"; do
  if grep -Fq "docs/decisions.md" "$instruction"; then fail "lite opt-out update left a decision-journal reference in $instruction"; fi
done
grep -Fq 'include_decision_log: false' "$PROF_B/.copier-answers.yml" || fail "Copier update did not record the decision-log opt-out"

(cd "$PROF_LITE_NO_LOG" && run_copier update --trust --defaults -d include_decision_log=true)
[ ! -e "$PROF_LITE_NO_LOG/docs/decisions.md" ] || fail "Copier update must not initialize a journal"
[ ! -e "$PROF_LITE_NO_LOG/.github/decision-sequence.toml" ] || fail "Copier update must not initialize a sequence"
(cd "$PROF_LITE_NO_LOG" && agent-ctl decision init --confirm-no-previous-ids && agent-ctl decision validate) || fail "decision init failed after enabling the journal"

echo "==> [POSIX] All Linux/macOS E2E checks, including pre-push, PASSED!"
