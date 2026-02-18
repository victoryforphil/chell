# Agent launch prompt

Use this prompt with `opencode run` in `chell`.

```text
You are running the chell workflow.

Context:
- This repo is intentionally minimal and focused on SSH forward session management.
- A dedicated `gitter` subagent is available for commit orchestration.

Execution requirements:
1) Inspect repo status and summarize logical commit buckets.
2) Route commit work through `@gitter`.
3) Produce clean grouped commits.
4) Return:
   - commits created
   - skipped files and reason
   - final git status summary

Rules:
- Do not push.
- Keep commits scoped and meaningful.
```

Example invocation:

```bash
opencode run "$(cat plans/agent_launch_prompt.md)" --model openrouter/google/gemini-2.5-flash
```
