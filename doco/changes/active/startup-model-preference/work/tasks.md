# Tasks

- [x] 1.1 Add the global model mark to the picker and shared config.
  - Acceptance: The picker-only Tab toggles a single exact model, shows its mark and never changes the current session or opens an effort page.
- [x] 2.1 Persist the last qualified model at correlated input admission.
  - Acceptance: A read-only startup, browse, confirmed route with no input, and rejected input do not write the last-used model. Existing state is migrated without rewriting conversation data.
- [x] 3.1 Apply launch and new-conversation precedence and model-level effort.
  - Dependencies: 1.1, 2.1
  - Acceptance: Fresh launch and <code>/new</code> use the agreed precedence, obey explicit-backend constraints and keep resumes independent. Model-level effort is validated before use; no native work starts before input.
- [x] 4.1 Verify behavior and synchronize current contracts.
  - Dependencies: 3.1
  - Acceptance: Scoped build and existing checks, plus isolated no-paid-turn UI and admission verification.

## Verification
- Isolated Windows terminal runs with local Pi, Codex and Antigravity fixtures exercised mark, replacement and clearing, explicit startup backend, first-send laziness, model-level effort, <code>/new</code>, rejected input, last-used fallback and local resume. A manually chosen effort used for a turn did not carry over. No live model turns ran.
- Migrated a disposable v5 database to v6 and confirmed the prior conversation survived and the new preference table was initially empty.
- The eagent build, key mapping (24), model defaults (2), architecture (11), workspace formatting, Clippy (warnings) and diff checks passed. No repository tests changed.
