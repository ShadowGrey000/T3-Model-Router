# Global Auto-Route Rule Template (Optional)

You can register `t3-model-router` in T3 Code v0.1.17 as an MCP server (with a native **Enabled / Disabled** toggle in T3 Code MCP Settings, both globally and per-project).

Because external MCP tools are lazy-loaded by default in T3 Code, an agent in a brand-new project may not call `router_mode` automatically unless your provider's global user rule file includes a short instruction.

If you want **zero-prompt automatic routing in every project**, copy the rule block below into your provider's global instruction file:
- **Antigravity**: `%USERPROFILE%\.gemini\config\GEMINI.md` (or `.agents/rules/model-router.md` inside a specific project)
- **Codex**: `%USERPROFILE%\.codex\AGENTS.md` (or `AGENTS.md` inside a specific project)

---

```markdown
## Default Smart Task Routing (`t3-model-router`)

When the `t3-model-router` MCP server is available:
1. For any non-trivial coding, debugging, refactoring, or multi-step task (skip trivial one-line Q&A unless asked), call `router_mode` first.
2. If `autoRoute` is `false`, do not auto-route unless the user asks.
3. If `autoRoute` is `true` or the user explicitly requests routing:
   - Call `router_plan` with the user's request and `workspace` set to the current project's root path.
   - Show the user the returned breakdown table (step, kind, account, model, effort, estimated tokens, and reason).
   - If `autoExecute` is `ConfirmFirst`, wait for user approval or overrides before running.
   - After approval or when `autoExecute` is `Automatic`, execute tasks in order:
     a. Call `router_next_dispatch(workspace=...)` to get `delegateTarget` (`providerInstanceId`, `model`, `options`) and the context-preserving `prompt`.
     b. Run the step via T3's `delegate_task` using that exact `delegateTarget` (call `orchestrator_capabilities` once per thread first).
     c. Call `router_record_result` with the same `workspace`, the dispatched `step`, the actual `account`, the `outcome` (`done`, `blocked`, `limit`, or `error`) and a concise `handoff` or error report.
     d. On `retry_with_fallback`, immediately retry the step with `nextTarget`; on `ask_user`, ask before switching; on `stop`, stop and report to the user.
4. Never bypass `AccountOrder`, never invent credentials, and clearly state that `SoftTokenBudget` estimates are local heuristics (not live provider balances).
```
