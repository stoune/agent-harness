---
name: verify-ts
description: Run Biome lint/format, TypeScript strict type-checking, dependency-cruiser architecture rules, and targeted tests.
---

# Skill: Verify TypeScript

## Execution Order

1. Lint and format check (if Biome is configured): `npx --no-install biome check .`
2. Strict type check: `npx --no-install tsc --noEmit`
3. Module boundary & cycle check (if `dependency-cruiser` is installed):
   - `npx --no-install depcruise --config .dependency-cruiser.cjs .`
4. Run targeted unit tests covering changed files.
5. Run `.\scripts\Invoke-FastGates.ps1` (or `./scripts/fast-gates.sh`) before finishing.
