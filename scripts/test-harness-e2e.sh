#!/usr/bin/env sh
# Cross-platform POSIX (/bin/sh) E2E suite for Linux, WSL, and macOS (zero Copilot login required).
set -eu

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)"
TMP_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/agent-harness-posix-e2e.XXXXXX")"

cleanup() {
  rm -rf "$TMP_ROOT"
}
trap cleanup EXIT INT TERM

fail() {
  echo "ASSERTION FAILED: $1" >&2
  exit 1
}

run_copier() {
  sh "$REPO_ROOT/scripts/invoke-copier.sh" "$@"
}

if ! command -v agent-ctl >/dev/null 2>&1; then
  echo "==> agent-ctl not in PATH; running install-harness.sh..."
  sh "$REPO_ROOT/scripts/install-harness.sh"
fi

# Verify skill installer in an isolated HOME so test runs stay side-effect-free.
FAKE_HOME="$TMP_ROOT/home"
mkdir -p "$FAKE_HOME/.copilot"
mkdir -p "$FAKE_HOME/.claude"
HOME="$FAKE_HOME" SKIP_AGENT_CTL_BUILD=1 sh "$REPO_ROOT/scripts/install-harness.sh" >/dev/null
[ -f "$FAKE_HOME/.agents/skills/bootstrap-harness/SKILL.md" ] || fail "missing global bootstrap-harness skill"
[ -f "$FAKE_HOME/.agents/skills/task/SKILL.md" ] || fail "missing global task skill"
[ -f "$FAKE_HOME/.agents/skills/stitch-mockup-to-prd/SKILL.md" ] || fail "missing global stitch-mockup-to-prd skill"
[ -f "$FAKE_HOME/.agents/skills/prd-to-rfc/SKILL.md" ] || fail "missing global prd-to-rfc skill"
[ -f "$FAKE_HOME/.copilot/skills/bootstrap-harness/SKILL.md" ] || fail "missing mirrored .copilot skill"
[ -f "$FAKE_HOME/.claude/skills/bootstrap-harness/SKILL.md" ] || fail "missing mirrored .claude skill"

# 1. Stage git-tagged template source for copier copy + copier update.
TPL_REPO="$TMP_ROOT/template-src"
mkdir -p "$TPL_REPO"
cp "$REPO_ROOT/copier.yml" "$TPL_REPO/"
cp -R "$REPO_ROOT/template" "$TPL_REPO/template"

git -C "$TPL_REPO" init -q -b main
git -C "$TPL_REPO" config user.name "POSIX E2E"
git -C "$TPL_REPO" config user.email "e2e@example.invalid"
git -C "$TPL_REPO" add .
git -C "$TPL_REPO" commit -q -m "chore: template v0.1.0"
git -C "$TPL_REPO" tag v0.1.0

# 2. Profile A: Kotlin Android + UI + Structural STE-UA (zero Python/Rust).
echo "==> [POSIX] Testing Profile A: Kotlin Android + UI + Structural STE-UA..."
PROF_A="$TMP_ROOT/kotlin-android-ui"
mkdir -p "$PROF_A"
git -C "$PROF_A" init -q -b feat/mobile
git -C "$PROF_A" config user.name "POSIX E2E"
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
[ -f "$PROF_A/.github/instructions/kotlin.instructions.md" ] || fail "missing kotlin.instructions.md"
[ -f "$PROF_A/CLAUDE.md" ] || fail "missing CLAUDE.md for all agent targets"
[ -f "$PROF_A/.claude/settings.json" ] || fail "missing Claude Code settings"
[ -f "$PROF_A/.agent/rules/harness.md" ] || fail "missing Antigravity harness rule"
[ ! -e "$PROF_A/.github/skills/learn-init" ] || fail "standard mode unexpectedly generated learning skills"
[ ! -e "$PROF_A/docs/learning" ] || fail "standard mode unexpectedly generated learning curricula"
grep -q 'Planning Workflow (`standard` Mode)' "$PROF_A/AGENTS.md" || fail "standard workflow changed unexpectedly"
if grep -q 'Learning Workflow' "$PROF_A/AGENTS.md"; then fail "standard workflow contains tutor instructions"; fi
grep -q '^@AGENTS.md$' "$PROF_A/CLAUDE.md" || fail "CLAUDE.md must import AGENTS.md"
grep -q 'agent-ctl hook pre-tool-use' "$PROF_A/.claude/settings.json" || fail "Claude settings must invoke the native pre-tool-use guardrail"
grep -q '^trigger: always_on$' "$PROF_A/.agent/rules/harness.md" || fail "Antigravity rule must declare its always_on trigger"
[ -f "$PROF_A/config/konsist/ArchitectureKonsistTest.kt" ] || fail "missing ArchitectureKonsistTest.kt"
[ ! -e "$PROF_A/tach.toml" ] || fail "unexpected tach.toml in Kotlin repo"
[ ! -e "$PROF_A/deny.toml" ] || fail "unexpected deny.toml in Kotlin repo"

# Simulate cloned/generated non-executable hooks (0644) and verify session-start + fast-gates.sh auto-heal +x!
chmod 0644 "$PROF_A/.githooks/pre-commit" "$PROF_A/.githooks/post-merge" "$PROF_A/scripts/fast-gates.sh"
SESSION_JSON="$(cd "$PROF_A" && agent-ctl hook session-start)"
echo "$SESSION_JSON" | grep -q '"additionalContext"' || fail "session-start did not emit additionalContext JSON"
[ -x "$PROF_A/.githooks/pre-commit" ] || fail "agent-ctl session-start did not auto-heal +x on .githooks/pre-commit"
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
git -C "$PROF_A" add .
git -C "$PROF_A" commit -q -m "feat: add T-002"
grep -q '\[`T-002`\](./tasks/T-002.md)' "$PROF_A/docs/roadmap.md" || fail "POSIX pre-commit did not sync T-002"
if LC_ALL=C grep -q "$(printf '\r')" "$PROF_A/docs/tasks/T-002.md"; then
  fail "POSIX pre-commit left CR bytes in T-002.md"
fi

# 3. Profile B: Rust + IaC + pre-tool-use guardrails + copier update.
echo "==> [POSIX] Testing Profile B: Rust + IaC + guardrails + copier update..."
PROF_B="$TMP_ROOT/rust-iac"
mkdir -p "$PROF_B"
git -C "$PROF_B" init -q -b feat/infra
git -C "$PROF_B" config user.name "POSIX E2E"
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

[ ! -e "$PROF_B/CLAUDE.md" ] || fail "unexpected CLAUDE.md for default agent target"
[ ! -e "$PROF_B/.claude/settings.json" ] || fail "unexpected Claude settings for default agent target"
[ ! -e "$PROF_B/.agent/rules/harness.md" ] || fail "unexpected Antigravity rule for default agent target"
[ -f "$PROF_B/.github/skills/task/SKILL.md" ] || fail "missing task/SKILL.md in default lite mode"
[ -f "$PROF_B/docs/decisions.md" ] || fail "missing docs/decisions.md in default lite mode"
[ ! -e "$PROF_B/.github/skills/learn-init" ] || fail "lite mode unexpectedly generated learning skills"
[ ! -e "$PROF_B/docs/learning" ] || fail "lite mode unexpectedly generated learning curricula"
grep -q 'Planning Workflow (`lite` Mode)' "$PROF_B/AGENTS.md" || fail "lite workflow changed unexpectedly"
grep -q '.github/skills/task/SKILL.md' "$PROF_B/AGENTS.md" || fail "lite workflow lost its task skill"
if grep -q 'Learning Workflow' "$PROF_B/AGENTS.md"; then fail "lite workflow contains tutor instructions"; fi
[ -f "$PROF_B/docs/QUICKSTART-AGENT.md" ] || fail "missing docs/QUICKSTART-AGENT.md starter walkthrough"
[ ! -e "$PROF_B/.github/skills/prd-to-rfc" ] || fail "unexpected prd-to-rfc skill in default lite mode"
grep -q "cargo-deny" "$PROF_B/docs/decisions.md" || fail "docs/decisions.md missing stack-tailored Rust starter row"

(cd "$PROF_B" && agent-ctl plan new "Add rate limiter" --priority P1 --sync >/dev/null)
[ -f "$PROF_B/docs/tasks/T-002.md" ] || fail "agent-ctl plan new did not create T-002.md"
grep -q '\[`T-002`\](./tasks/T-002.md)' "$PROF_B/docs/roadmap.md" || fail "agent-ctl plan new --sync did not update roadmap.md"

# 4. Learn mode with every beginner track enabled.
echo "==> [POSIX] Testing Learn mode and selected curricula..."
PROF_LEARN="$TMP_ROOT/learning-tracks"
mkdir -p "$PROF_LEARN"
git -C "$PROF_LEARN" init -q -b main
git -C "$PROF_LEARN" config user.name "POSIX E2E"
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
(cd "$PROF_LEARN" && ./scripts/fast-gates.sh)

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
(cd "$PROF_B" && ./scripts/fast-gates.sh)
git -C "$PROF_B" add .
git -C "$PROF_B" commit -q -m "chore: bootstrap Prof B"

printf '\n- Enforce remote state locking.\n' >> "$TPL_REPO/template/.github/instructions/{% if stack_iac %}iac.instructions.md{% endif %}"
git -C "$TPL_REPO" add .
git -C "$TPL_REPO" commit -q -m "feat: template v0.2.0"
git -C "$TPL_REPO" tag v0.2.0

(cd "$PROF_B" && run_copier update --trust --defaults)
grep -q "Enforce remote state locking." "$PROF_B/.github/instructions/iac.instructions.md" || fail "copier update missed v0.2.0 change"
grep -q "Custom gateway port 9443." "$PROF_B/AGENTS.md" || fail "copier update lost local AGENTS.md note"

echo "==> [POSIX] All Linux/macOS E2E checks PASSED!"
