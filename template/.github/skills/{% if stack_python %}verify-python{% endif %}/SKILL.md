---
name: verify-python
description: Run Python lint, format, module boundary (tach), static type (mypy), and targeted pytest checks via uv.
---

# Skill: Verify Python

## Execution Order

1. Lint and format check:
   - `uv run --locked ruff check`
   - `uv run --locked ruff format --check`
2. Module and external dependency boundaries (if `tach` is installed):
   - `tach check`
   - `tach check-external`
3. Static type verification:
   - `uv run --locked mypy .`
4. Targeted tests covering modified behavior:
   - `uv run --locked pytest -q <path/to/test_module.py>`
5. Run `.\scripts\Invoke-FastGates.ps1` (or `./scripts/fast-gates.sh`) before finishing.
