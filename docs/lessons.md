# Lessons Learned — agent-harness

Structured post-mortem checks recorded via `agent-ctl lesson add`.

## Lesson

- Symptom: Python boundary checks fail or silently skip when tach is absent from PATH
- Wrong assumption: A dev dependency is available as a global executable
- Required check: Run Tach through uv run --locked when tach.toml exists
- Regression test: Generate Python profiles and verify both gates without global Tach, including failure propagation
