# Repository Tooling

```sh
uvx pre-commit install
uvx pre-commit run --all-files
uv run --project .codex python -m unittest discover -s .codex/hooks -p '*_test.py'
python -m unittest scripts.tests.test_validate_docs
python scripts/validate_docs.py
for skill in .claude/skills/*; do
  uv run --locked --project .codex python .claude/skills/skill-creator/scripts/quick_validate.py "$skill"
done
uv run --locked --project .codex --with 'pytest==9.1.1' python -m pytest .claude/skills/skill-creator/scripts -q
```

CI gives each quality check one owner: the Rust job runs the full Rust gate,
and explicit frontend steps run read-only format/lint/typecheck. Its repository
hook step omits those duplicate calls only; local commits still run all hooks.

Each inherited skill's companion scripts and references are preserved. Service
examples inside those skills are not runnable unless the referenced package and
infrastructure exist. Audit checkpoints start fresh; no Azents audit state is
inherited.

The Claude startup hook installs pre-commit. Codex hooks load path-scoped rules.
The optional upstream Claude marketplace plugin is not required or enabled.

Empty layout directories do not select a backend framework, runtime protocol,
cloud provider, or local adapter architecture.
