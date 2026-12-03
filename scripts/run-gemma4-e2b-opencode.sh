#!/usr/bin/env sh
set -eu

MODEL="${UNSLOTH_MODEL:-unsloth/gemma-4-E2B-it-qat-GGUF:UD-Q4_K_XL}"

if ! command -v unsloth >/dev/null 2>&1; then
  echo "ERROR: Unsloth Studio CLI was not found. Install Unsloth Studio first." >&2
  echo "Install guide: https://unsloth.ai/docs/new/studio/install" >&2
  exit 1
fi

exec unsloth start opencode --model "$MODEL" --disable-tools "$@"
