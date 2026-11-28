# Chat modal glass

Confirmed 2026-11-28 KST. These static component renders preserve the reviewed
modal material, settings order, and in-sheet navigation. They use fictional
conversation data and do not perform navigation, save settings, or read a backend.

- [Work Status, mobile dark](dark-390-activity.html)
- [Centered model picker, mobile dark](dark-390-model.html)
- [Codex setup, mobile dark](dark-390-codex.html)
- [Read-only System prompt, mobile dark](dark-390-prompt.html)
- [Work Status, desktop light](light-1280-activity.html)

Captured in Chromium at 390×844 and 1280×844, Korean, 1× scale, reduced motion.
Replayed over loopback with JavaScript and external requests blocked. The five
states share 16 local assets, approximately 2.5 MiB total. Fonts and artwork use
the provenance in [ASSETS.md](../ASSETS.md). Full history includes a media fixture
and is verified in interactive Storybook rather than flattened into this archive.
See [DESIGN.md](../../../../../DESIGN.md) for the reusable material rules.
