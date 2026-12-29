#!/usr/bin/env sh
set -eu

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)"
SKILLS_LIST="${HARNESS_SKILLS:-bootstrap-harness task stitch-mockup-to-prd prd-to-rfc board qwen-svg}"

chmod +x "$SCRIPT_DIR/install-harness.sh" "$SCRIPT_DIR/build-agent-ctl.sh" "$SCRIPT_DIR/invoke-copier.sh" 2>/dev/null || true

if [ "${SKIP_AGENT_CTL_BUILD:-0}" != "1" ]; then
  sh "$SCRIPT_DIR/build-agent-ctl.sh"
fi

if ! command -v copier >/dev/null 2>&1; then
  if command -v uv >/dev/null 2>&1; then
    uv tool install copier
  else
    echo "WARN: copier not found in PATH; use scripts/invoke-copier.sh (Docker fallback) or install copier." >&2
  fi
fi

mkdir -p "$HOME/.agents/skills"
for SKILL_NAME in $SKILLS_LIST; do
  SKILL_SRC="$REPO_ROOT/skills/$SKILL_NAME/SKILL.md"
  if [ ! -f "$SKILL_SRC" ]; then
    echo "ERROR: skill '$SKILL_NAME' not found at $SKILL_SRC" >&2
    exit 1
  fi
  mkdir -p "$HOME/.agents/skills/$SKILL_NAME"
  cp "$SKILL_SRC" "$HOME/.agents/skills/$SKILL_NAME/SKILL.md"
  echo "Installed global skill /$SKILL_NAME -> $HOME/.agents/skills/$SKILL_NAME/SKILL.md"
  if [ -d "$HOME/.copilot" ]; then
    mkdir -p "$HOME/.copilot/skills/$SKILL_NAME"
    cp "$SKILL_SRC" "$HOME/.copilot/skills/$SKILL_NAME/SKILL.md"
  fi
  if [ -d "$HOME/.claude" ]; then
    mkdir -p "$HOME/.claude/skills/$SKILL_NAME"
    cp "$SKILL_SRC" "$HOME/.claude/skills/$SKILL_NAME/SKILL.md"
  fi
done

printf '%s\n' "$REPO_ROOT" > "$HOME/.agents/harness-source.txt"
chmod +x "$SCRIPT_DIR/build-agent-ctl.sh" "$SCRIPT_DIR/invoke-copier.sh"
