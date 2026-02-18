---
description: Create clean, grouped commits for all current changes
agent: build
---

Route commit execution through `@gitter`.

Goal:

- Turn the current working tree into a clean set of meaningful commits (not a single `git add -A` dump)
- End with a clean `git status`

Process:

1. Inspect the repository state (`git status`, staged/unstaged diffs, and recent commit titles for style).
2. Build one global "giant diff" summary, then split into logical commit units (feature, fix, docs, config, refactor, etc.).
3. For each commit unit:
   - Stage only the relevant files.
   - Write a commit title using this repo format:
     - `{Component/Meta} // {Optional Addition} // {Short Description} (Optional,Tags)`
   - Add a short commit body rationale and signature when possible.
4. Repeat until all intended tracked changes are committed.
5. Confirm final `git status --short` is clean.
6. If anything remains, either commit it intentionally or list it as explicitly skipped with reason.

Rules:

- Prefer multiple small meaningful commits over one large mixed commit.
- Do not commit likely secret files (`.env`, credentials, private keys).
- Do not push.
- If no commit-worthy changes exist, report that clearly.

Return:

- Commit list in order (hash + title + files)
- Any skipped files and why
- Final `git status` summary
