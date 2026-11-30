#!/usr/bin/env sh
# Build or install standalone native `agent-ctl` (uses local cargo if present, otherwise one-shot Docker build).
set -eu

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)"
MODE="${AGENT_CTL_BUILD_MODE:-auto}"
INSTALL_DIR="${AGENT_CTL_INSTALL_DIR:-$HOME/.cargo/bin}"

if [ "$MODE" = "auto" ]; then
  if command -v cargo >/dev/null 2>&1; then
    MODE="native"
  else
    MODE="docker"
  fi
fi

if [ "$MODE" = "native" ]; then
  cargo clippy --manifest-path "$REPO_ROOT/agent-ctl/Cargo.toml" --all-targets -- -D warnings
  cargo test --manifest-path "$REPO_ROOT/agent-ctl/Cargo.toml"
  cargo install --path "$REPO_ROOT/agent-ctl" --locked --force
else
  if ! command -v docker >/dev/null 2>&1; then
    echo "ERROR: neither cargo nor docker is available in PATH." >&2
    exit 1
  fi
  OS_NAME="$(uname -s)"
  ARCH_NAME="$(uname -m)"
  case "$OS_NAME:$ARCH_NAME" in
    Linux:x86_64)
      TARGET="x86_64-unknown-linux-musl"
      ;;
    Linux:aarch64|Linux:arm64)
      TARGET="aarch64-unknown-linux-musl"
      ;;
    MINGW*:x86_64|MSYS*:x86_64|CYGWIN*:x86_64)
      TARGET="x86_64-pc-windows-gnu"
      ;;
    Darwin:*)
      echo "ERROR: Docker cannot build native signed macOS binaries without Apple SDK; install Rust via rustup or Homebrew." >&2
      exit 1
      ;;
    *)
      echo "ERROR: unsupported Docker cross-build host '$OS_NAME:$ARCH_NAME'. Install Rust locally." >&2
      exit 1
      ;;
  esac
  mkdir -p "$INSTALL_DIR"
  docker build \
    --file "$REPO_ROOT/docker/Dockerfile.agent-ctl" \
    --build-arg "TARGET=$TARGET" \
    --target artifact \
    --output "type=local,dest=$INSTALL_DIR" \
    "$REPO_ROOT"
  if [ -f "$INSTALL_DIR/agent-ctl" ]; then
    chmod +x "$INSTALL_DIR/agent-ctl"
  fi
  echo "Installed standalone native agent-ctl into $INSTALL_DIR via one-shot Docker build."
fi
