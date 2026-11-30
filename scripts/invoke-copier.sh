#!/usr/bin/env sh
# One-shot Copier launcher: prefers native `copier` or `uvx`, falls back to ephemeral Docker container if neither is installed.
set -eu

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

if command -v copier >/dev/null 2>&1; then
  exec copier "$@"
fi

if command -v uvx >/dev/null 2>&1; then
  exec uvx --from copier copier "$@"
fi

if command -v uv >/dev/null 2>&1; then
  exec uv tool run --from copier copier "$@"
fi

if command -v docker >/dev/null 2>&1; then
  WORK_DIR="$(pwd)"
  EXTRA_MOUNTS=""
  for ARG in "$@"; do
    if [ "$ARG" != "." ] && [ -d "$ARG" ]; then
      ABS_SRC="$(CDPATH= cd -- "$ARG" && pwd)"
      EXTRA_MOUNTS="$EXTRA_MOUNTS -v $ABS_SRC:$ABS_SRC:ro"
    fi
  done
  if [ -f "$WORK_DIR/.copier-answers.yml" ]; then
    ANS_SRC="$(sed -n 's/^_src_path:[[:space:]]*//p' "$WORK_DIR/.copier-answers.yml" | head -n 1 | tr -d '"' | tr -d "'")"
    if [ -n "$ANS_SRC" ] && [ -d "$ANS_SRC" ]; then
      ABS_ANS="$(CDPATH= cd -- "$ANS_SRC" && pwd)"
      EXTRA_MOUNTS="$EXTRA_MOUNTS -v $ABS_ANS:$ABS_ANS:ro"
    fi
  fi
  # shellcheck disable=SC2086
  exec docker run --rm \
    -u "$(id -u):$(id -g)" \
    -e HOME=/tmp \
    -e UV_CACHE_DIR=/tmp/uv-cache \
    -e GIT_CONFIG_COUNT=3 \
    -e GIT_CONFIG_KEY_0=user.name \
    -e GIT_CONFIG_VALUE_0="Copier Runner" \
    -e GIT_CONFIG_KEY_1=user.email \
    -e GIT_CONFIG_VALUE_1="copier@example.invalid" \
    -e GIT_CONFIG_KEY_2=safe.directory \
    -e GIT_CONFIG_VALUE_2="*" \
    $EXTRA_MOUNTS \
    -v "$WORK_DIR:$WORK_DIR" \
    -w "$WORK_DIR" \
    ghcr.io/astral-sh/uv:python3.12-bookworm \
    uvx --from copier copier "$@"
fi

echo "ERROR: neither copier, uv, nor docker was found in PATH." >&2
exit 1
