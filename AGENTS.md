# AGENTS.md

agent-desktop is a tool that AI agents invoke, not an agent: a Rust CLI and C library that reads native
accessibility trees and returns JSON with ref-based element ids. The observe-act loop lives in the caller.
It embeds no LLM, has no GUI or interactive prompt, and does not automate web pages (use agent-browser).

Every fix must work through the platform's shared accessibility and lifecycle contracts across applications,
never an app-specific branch. `scripts/check-no-app-names.sh` and `scripts/check_architecture.py` enforce the
mechanical parts; establishing that a change works in more than one app and toolkit is still the author's job.

Fix the root cause, not the reported instance, and verify the real behavior rather than only a green suite.
`bash scripts/verify.sh --help` lists the host-scoped gates; `scripts/check_architecture.py` enforces the
dependency direction. Tests and `docs/json-output.md` are the behavior contract. Write prose with
`.agents/skills/technical-writer/SKILL.md` and run `python3 scripts/check_prose.py`.

The crate layout and command surface are code, not prose: use `cargo metadata --no-deps --format-version 1`
and `agent-desktop --help` instead of a copied map.
