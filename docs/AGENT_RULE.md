# Optional rule for automatic routing

T3 Code can load MCP tools only when they are needed, so a new chat may not call the router by itself. To route coding requests without asking for it, add the block below to your provider's global instructions:

- **Codex:** `%USERPROFILE%\.codex\AGENTS.md`, or `AGENTS.md` in one project
- **Claude:** `%USERPROFILE%\.claude\CLAUDE.md`, or `CLAUDE.md` in one project
- **Antigravity:** `%USERPROFILE%\.gemini\config\GEMINI.md`, or `.agents/rules/model-router.md` in one project

The rule still follows the **Router** switch. When it is off, the chat routes only when you ask.

---

```markdown
## Default Smart Task Routing (`t3-model-router`)

When the `t3-model-router` MCP server is available:
1. For any non-trivial coding, debugging, refactoring, or multi-step task (skip trivial one-line Q&A unless asked), call `router_mode` first.
2. If `autoRoute` is `false`, do not auto-route unless the user asks.
3. If `autoRoute` is `true` or the user explicitly requests routing:
   - Call `router_plan` with the user's request and `workspace` set to the current project's root path.
   - If `router_plan` returns `action=choose_routes`, evaluate the full request, select eligible accounts, models and efforts, then repeat `router_plan` with the same arguments plus `aiDecision` as instructed. Keep the revision unchanged. Only dispatch a validated saved plan.
   - Use the saved routing mode unless the user requests a one-time override. Prompt sends the original text once. Auto routes the requested actions. Mission follows the selected script or workflow.
   - Show the breakdown before confirmation. In Prompt mode relay the normal reply and supply the result status yourself. Never add a handoff instruction to the prompt.
   - If `autoExecute` is `ConfirmFirst`, wait for user approval or overrides before running.
   - After approval or when `autoExecute` is `Automatic`, execute tasks in order:
     a. Call `router_next_dispatch(workspace=...)` to get `delegateTarget` (`providerInstanceId`, `model`, `options`) and the context-preserving `prompt`.
     b. Run the step via T3's `delegate_task` using that exact `delegateTarget` (call `orchestrator_capabilities` once per thread first).
     c. Call `router_record_result` with the same `workspace`, the dispatched `step`, the actual `account`, the `outcome` (`done`, `blocked`, `limit`, or `error`) and a concise `handoff` or error report.
     d. On `retry_with_fallback`, immediately retry the step with `nextTarget`; on `ask_user`, ask before switching; on `stop`, stop and report to the user.
4. Never bypass `AccountOrder`, never invent credentials, and clearly state that `SoftTokenBudget` estimates are local heuristics (not live provider balances).
```
