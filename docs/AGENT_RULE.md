# Optional manual MCP instructions

The custom frontend intercepts regular desktop submissions when Router is on. The following instructions are for manual MCP routing from a client or frontend outside that submission hook. Place them in one of these files if the client needs help discovering the tools:

- **Codex:** `%USERPROFILE%\.codex\AGENTS.md`, or `AGENTS.md` in one project
- **Claude:** `%USERPROFILE%\.claude\CLAUDE.md`, or `CLAUDE.md` in one project
- **Antigravity:** `%USERPROFILE%\.gemini\config\GEMINI.md`, or `.agents/rules/model-router.md` in one project

Use the custom frontend for guaranteed preflight on its supported composer paths. A provider instruction depends on the chat model reading and following it after the run begins.

---

```markdown
## Manual Task Routing (`t3-model-router`)

When the `t3-model-router` MCP server is available:
1. Use these tools when the user explicitly requests manual MCP routing. If T3 Code has routed the submission already, execute the current task directly.
2. Call `router_mode` to read the saved defaults.
3. To route the requested task:
   - Call `router_plan` with the user's request and `workspace` set to the current project's root path.
   - If `router_plan` returns `action=choose_routes`, evaluate the full request, select eligible accounts, models and efforts, then repeat `router_plan` with the same arguments plus `aiDecision` as instructed. Keep the revision unchanged. Only dispatch a validated saved plan.
   - Use the saved routing mode unless the user requests a one-time override. Prompt sends the original text once. Auto routes the requested actions. Mission follows the selected script or workflow.
   - Show the breakdown before confirmation. In Prompt mode relay the normal reply and supply the result status yourself. Never add a handoff instruction to the prompt.
   - If `autoExecute` is `ConfirmFirst`, wait for user approval or overrides before running.
   - After approval or when `autoExecute` is `Automatic`, execute tasks in order:
     a. Call `router_next_dispatch(workspace=...)` to get `delegateTarget` (`providerInstanceId`, `model`, `options`) and the context-preserving `prompt`.
     b. Run the step via T3's `delegate_task` using that exact `delegateTarget` (call `orchestrator_capabilities` once per thread first).
     c. Call `router_record_result` with the same `workspace`, the dispatched `step`, the actual `account`, the `outcome` (`done`, `blocked`, `limit`, or `error`) and a concise `handoff` or error report.
     d. On `retry_with_fallback`, immediately retry the step with `nextTarget`; on `wait_and_retry`, wait `retryAfterSeconds` and call `router_next_dispatch` again; on `ask_user`, ask before switching; on `stop`, stop and report to the user.
4. Never bypass `AccountOrder`, never invent credentials, and clearly state that `SoftTokenBudget` estimates are local heuristics (not live provider balances).
```
