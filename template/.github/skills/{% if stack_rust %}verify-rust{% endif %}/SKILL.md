---
name: verify-rust
description: Run Rust formatting, zero-warning Clippy, targeted tests, and cargo-deny checks.
---

# Skill: Verify Rust

## Execution Order

1. On Windows MSVC environments without `cl.exe` in `PATH`, initialize VS DevShell in the same shell call before invoking `cargo`.
2. Check formatting: `cargo fmt --all -- --check`
3. Run strict lints: `cargo clippy --workspace --all-targets --locked -- -D warnings`
4. Run targeted unit/integration tests covering modified modules: `cargo test --locked <selector>`
5. If `Cargo.toml` or `Cargo.lock` changed and `cargo-deny` is installed, run: `cargo deny check licenses bans sources`
6. Run `.\scripts\Invoke-FastGates.ps1` (or `./scripts/fast-gates.sh`) before finishing.
