// Restored from the previous custom frontend. Nightly bindings are supplied by the installer.
function AllCodexUsage(props, { getProviders, useShowUsed, Section, NativeUsage, runtime }) {
 const providers = getProviders(props.environmentId, props.cwd);
 const showUsed = useShowUsed();
 const { jsx, jsxs, Fragment } = runtime;
 const codexProviders = providers.filter(provider => provider.driver === "codex" && provider.enabled !== false);
 const antigravityProviders = providers.filter(provider => provider.driver === "antigravity" && provider.enabled !== false);
 // Gateways such as OpenRouter share the Claude driver but report no limits.
 const claudeProviders = providers.filter(provider => provider.driver === "claudeAgent" && provider.enabled !== false
  && !provider.usageLimits?.unavailable && provider.usageLimits?.windows?.length);
 const isActive = provider => provider.instanceId === props.providerInstanceId;
 const availableWindows = provider => {
  const limits = provider.usageLimits;
  return limits?.unavailable ? [] : limits?.windows ?? [];
 };
 const identityOf = provider => {
  const email = provider.auth?.email?.trim().toLowerCase();
  return email ? JSON.stringify([email, provider.auth?.workspaceId || null]) : null;
 };

 const renderBar = (label, window, key) => {
  const used = Number.isFinite(window?.usedPercent) ? Math.max(0, Math.min(100, window.usedPercent)) : null;
  const left = used === null ? null : 100 - used;
  const value = showUsed ? used : left;
  const date = new Date(window?.resetsAt ?? NaN);
  const reset = Number.isFinite(date.getTime())
   ? date.toLocaleString(undefined, { weekday: "short", hour: "2-digit", minute: "2-digit" })
   : null;
  const color = left <= 10 ? "#ef6666" : left <= 25 ? "#e9ad49" : "#48b99b";
  return jsxs("div", {
   className: "mt-1",
   title: reset ? "Resets " + date.toLocaleString() : undefined,
   children: [
    jsxs("div", {
     className: "flex flex-wrap items-baseline gap-x-1.5",
     children: [
      jsx("span", { children: label }),
      jsx("span", { className: "ms-auto text-muted-foreground", children: reset ? "Reset " + reset : null }),
      jsx("span", { className: "tabular-nums", children: value === null ? "Unavailable" : Math.round(value) + "%" })
     ]
    }),
    jsx("div", {
     className: "h-1 overflow-hidden rounded bg-muted",
     "aria-hidden": true,
     children: value === null ? null : jsx("div", { style: { height: "100%", width: value + "%", background: color } })
    })
   ]
  }, key);
 };

 const renderProvider = (provider, bars, shared = false) => {
  const name = provider.displayName?.trim() || provider.instanceId;
  return jsxs("div", {
   className: "mt-2",
   children: [
    jsxs("div", {
     className: "flex items-baseline gap-x-1.5",
     children: [
      jsx("span", { className: "min-w-0 truncate", title: name, children: name }),
      isActive(provider) ? jsx("span", { className: "text-muted-foreground", children: "Active" }) : null,
      shared ? jsx("span", {
       className: "text-muted-foreground",
       title: "Another enabled Codex instance uses the same sign-in",
       children: "Same sign-in"
      }) : null
     ]
    }),
    ...bars
   ]
  }, provider.instanceId);
 };

 const renderSection = (key, title, rows) => rows.length ? jsx(Section, {
  headingId: "all-" + key,
  showHeading: false,
  title,
  children: jsx("div", {
   className: "px-2.5 text-xs",
   children: jsxs(Fragment, {
    children: [
     jsx("div", { className: "text-muted-foreground", children: title + (showUsed ? " (used)" : " (left)") }),
     rows
    ]
   })
  })
 }, key) : null;

 const codexRows = codexProviders.map(provider => {
  const identity = identityOf(provider);
  const shared = identity !== null && codexProviders.some(other => other !== provider && identityOf(other) === identity);
  const windows = availableWindows(provider);
  const session = windows.find(window => window.windowDurationMins === 300)
   ?? windows.find(window => window.kind === "session" || /5\s*-?\s*h|session/i.test(window.label ?? ""));
  const weekly = windows.find(window => window.windowDurationMins === 10080)
   ?? windows.find(window => window.kind === "weekly" || /week|7\s*-?\s*day/i.test(window.label ?? ""));
  return renderProvider(provider, [renderBar("5h", session, "5h"), renderBar("Weekly", weekly, "Weekly")], shared);
 });

 const antigravityRows = antigravityProviders.map(provider => {
  const windows = availableWindows(provider);
  const bars = windows.map((window, index) => {
   const kind = window.kind?.replace(/^./, first => first.toUpperCase());
   let label = window.label?.trim() || kind || "Limits";
   const id = window.id?.toLowerCase() ?? "";
   if (id.startsWith("gemini-") && !/\bGemini\b/i.test(label)) {
    label = "Gemini " + label;
   } else if (id.startsWith("3p-") && !/\b(?:Claude|GPT)\b/i.test(label)) {
    label = "Claude/GPT " + label;
   }
   return renderBar(label, window, window.id ? `${window.kind}:${window.id}` : index);
  });
  return renderProvider(provider, bars.length ? bars : [renderBar("Limits", null, "unavailable")]);
 });
 const claudeRows = claudeProviders.map(provider => renderProvider(provider, availableWindows(provider).map((window, index) =>
  renderBar(window.windowDurationMins === 300 ? "5h" : window.label?.trim() || "Limit", window, window.id ?? index))));
 const activeHasCustomUsage = codexProviders.some(isActive) || claudeProviders.some(isActive)
  || antigravityProviders.some(provider => isActive(provider) && availableWindows(provider).length > 0);

 return jsxs(Fragment, {
  children: [
   renderSection("codex-usage", "Codex usage", codexRows),
   renderSection("claude-usage", "Claude usage", claudeRows),
   renderSection("antigravity-usage", "Antigravity usage", antigravityRows),
   activeHasCustomUsage ? null : jsx(NativeUsage, props, "original")
  ]
 });
}
module.exports = AllCodexUsage;
