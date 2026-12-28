// The limits of all accounts in Thread Details: the figures of T3's own Usage page in the look
// of a terminal, after the system24 theme. router.css has the style. The installer copies this one function into T3's code, so everything it needs is inside it.
function AllCodexUsage(props, { getProviders, useShowUsed, Section, NativeUsage, Icon, runtime, now = Date.now(), groupBy = "limit", onGroupByChange }) {
 const providers = getProviders(props.environmentId, props.cwd);
 const showUsed = useShowUsed();
 const { jsx, jsxs, Fragment } = runtime;
 const drivers = [
  { driver: "codex", name: "Codex", color: "currentColor" },
  // Gateways such as OpenRouter share the Claude driver but report no limits.
  { driver: "claudeAgent", name: "Claude", color: "#d97757", reportedOnly: true },
  { driver: "antigravity", name: "Antigravity", color: "#8c7bd1" }
 ];
 // T3 weighs plans by size, but only when it knows the plan of every account in a group.
 const planSizes = {
  codex: { "ChatGPT Plus Subscription": 1, "ChatGPT Pro 100 Subscription": 5, "ChatGPT Pro 200 Subscription": 20 }
 };
 const isActive = provider => provider.instanceId === props.providerInstanceId;
 const nameOf = provider => provider.displayName?.trim() || provider.instanceId;
 const windowsOf = provider => provider.usageLimits?.unavailable ? [] : provider.usageLimits?.windows ?? [];
 const percent = value => Math.max(0, Math.min(100, value));
 const shown = used => Math.round(showUsed ? used : 100 - used);
 const timeOf = window => {
  const time = Date.parse(window.resetsAt ?? "");
  return Number.isFinite(time) ? time : null;
 };
 const duration = ms => {
  const minutes = Math.max(1, Math.floor(ms / 60000)), hours = Math.floor(minutes / 60), days = Math.floor(hours / 24);
  return days ? `${days}d ${hours % 24}h` : hours ? `${hours}h ${minutes % 60}m` : `${minutes}m`;
 };
 // The part of the window that is over, from 0 to 1.
 const elapsedOf = window => {
  const resets = timeOf(window), length = window.windowDurationMins * 60000;
  return resets === null || !(length > 0) ? null : Math.max(0, Math.min(1, 1 - (resets - now) / length));
 };
 const identityOf = provider => {
  const email = provider.auth?.email?.trim().toLowerCase();
  return provider.driver === "codex" && email ? JSON.stringify([email, provider.auth?.workspaceId || null]) : provider.instanceId;
 };
 // A session has nothing left while the weekly limit is used up, whatever it reports.
 const effective = (provider, window) => {
  const used = percent(window.usedPercent);
  const weekly = window.kind === "session" && windowsOf(provider).find(other => other.usedPercent >= 100
   && (provider.driver === "codex" ? other.kind === "weekly" : provider.driver === "claudeAgent" && other.id === "seven_day"));
  if (!weekly) return { provider, window, used, refill: used };
  const ends = timeOf(weekly), own = timeOf(window);
  const outlasts = own !== null && ends !== null && own > ends;
  return {
   provider, used: 100, refill: outlasts && used < 100 ? 100 - used : 100,
   window: { ...window, resetsAt: (outlasts && used >= 100 ? window : weekly).resetsAt, windowDurationMins: undefined }
  };
 };
 const labelOf = window => {
  const label = window.label?.trim() || window.kind?.replace(/^./, first => first.toUpperCase()) || "Limit";
  const id = window.id?.toLowerCase() ?? "";
  if (id.startsWith("gemini-") && !/\bGemini\b/i.test(label)) return "Gemini " + label.toLowerCase();
  if (id.startsWith("3p-") && !/\b(?:Claude|GPT)\b/i.test(label)) return "Claude and GPT " + label.toLowerCase();
  return label;
 };
 const svg = (paths, className) => jsx("svg", {
  className, viewBox: "0 0 24 24", "aria-hidden": true, children: paths.map(d => jsx("path", { d }, d))
 });
 const paces = {
  ahead: ["Ahead of pace: spending faster than the window elapses", ["M16 7h6v6", "m22 7-8.5 8.5-5-5L2 17"]],
  on: ["On pace with the window", ["m12 14 4-4", "M3.34 19a10 10 0 1 1 17.32 0"]],
  under: ["Under pace: headroom left for the rest of the window", ["M16 17h6v-6", "m22 17-8.5-8.5-5 5L2 7"]]
 };
 const lowness = left => left <= 10 ? "empty" : left <= 25 ? "low" : undefined;
 const ticket = ["M2 9a3 3 0 0 1 0 6v2a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-2a3 3 0 0 1 0-6V7a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2Z", "M13 5v2", "M13 17v2", "M13 11v2"];

 // One account in one limit.
 const renderBar = ({ provider, window, used, refill }, color, named) => {
  const name = nameOf(provider), value = shown(used), left = 100 - used;
  const resets = timeOf(window), elapsed = elapsedOf(window);
  const credits = provider.usageLimits.resetCredits?.availableCount ?? 0;
  const time = resets === null ? null : resets > now ? duration(resets - now) : "now";
  // Stripes mark what the next reset gives back.
  const restores = resets === null ? 0 : Math.min(used, refill);
  const facts = [
   `${name}: ${value}% ${showUsed ? "used" : "left"}`,
   isActive(provider) ? "Active in this chat" : null,
   resets === null ? null : "Resets " + new Date(resets).toLocaleString(undefined, { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }),
   elapsed === null ? null : `Even pace: ${shown(elapsed * 100)}% ${showUsed ? "used" : "left"} by now`,
   credits ? `${credits} reset ${credits === 1 ? "credit" : "credits"} banked` : null
  ].filter(Boolean);
  const width = percent(showUsed ? used : left);
  const content = () => [
   named ? jsxs("span", { className: "t3-router-limit-name", "data-active": isActive(provider), children: [
    jsx("span", { children: name }),
    jsx("b", { "data-low": lowness(left), children: value + "%" })
   ] }, "name") : null,
   time || credits ? jsxs("span", { className: "t3-router-limit-reset", children: [
    time ? "↻ " + time + (credits ? " ·" : "") : null,
    credits ? svg(ticket) : null,
    credits || null
   ] }, "reset") : null
  ];
  return jsxs("div", {
   className: "t3-router-limit-bar", role: "img", title: facts.join("\n"), "aria-label": facts.join(", "),
   style: { "--account-color": /^#[0-9a-f]{6}$/i.test(provider.accentColor?.trim() ?? "") ? provider.accentColor.trim() : color },
   children: [
    restores > 0 ? jsx("s", { style: showUsed ? { left: used - restores + "%", width: restores + "%" } : { right: 0, width: restores + "%" } }) : null,
    ...content(),
    // The same text once more in dark, cut off where the filled part ends.
    jsx("div", { className: "t3-router-limit-fill", style: { clipPath: `inset(0 ${100 - width}% 0 0)` }, children: content() }),
    elapsed === null ? null : jsx("u", { style: { left: `clamp(3px, ${shown(elapsed * 100)}%, calc(100% - 3px))` } })
   ]
  }, provider.instanceId);
 };

 // One limit of all accounts of a provider.
 const renderLimit = ({ key, label, members }, { driver, color }, named) => {
  // Two instances with the same sign-in share one limit, so it counts once.
  const counted = members.filter((member, i) => members.findIndex(other => identityOf(other.provider) === identityOf(member.provider)) === i);
  const plans = counted.map(member => /^(?:session|weekly)$/.test(member.window.kind) ? planSizes[driver]?.[member.provider.auth?.label] : undefined);
  const sizes = plans.every(Boolean) ? plans : counted.map(() => 1);
  const average = (list, value) => {
   const total = list.reduce((sum, i) => sum + sizes[i], 0);
   return total ? list.reduce((sum, i) => sum + value(counted[i]) * sizes[i], 0) / total : null;
  };
  const all = counted.map((_, i) => i), timed = all.filter(i => elapsedOf(counted[i].window) !== null);
  const used = average(all, member => member.used), left = 100 - used;
  const ahead = timed.length ? average(timed, member => member.used - elapsedOf(member.window) * 100) : null;
  const pace = ahead === null ? null : paces[ahead > 5 ? "ahead" : ahead < -5 ? "under" : "on"];
  const total = sizes.reduce((sum, size) => sum + size, 0);
  const next = counted.map((member, i) => ({ at: timeOf(member.window), restores: Math.round(member.refill * sizes[i] / total) }))
   .filter(reset => reset.at > now && reset.restores > 0).sort((a, b) => a.at - b.at)[0];
  return jsxs("div", {
   className: "t3-router-limit",
   children: [
    jsxs("header", { children: [
     jsx("span", { children: label }),
     jsxs("p", { children: [
      jsx("strong", { "data-low": lowness(left), children: shown(used) + "%" }),
      showUsed ? "used" : "left",
      pace ? jsx("span", { role: "img", title: pace[0], "aria-label": pace[0], children: svg(pace[1]) }) : null
     ] })
    ] }),
    ...members.map(member => renderBar(member, color, named)),
    next && counted.length > 1 ? jsxs("small", {
     title: "The next reset gives back this much of the total",
     children: [jsx("b", { children: `↻ +${next.restores}%` }), "in " + duration(next.at - now)]
    }) : null
   ]
  }, key);
 };

 const byAccount = groupBy === "account";
 const order = { session: 0, weekly: 1, monthly: 2 };
 const familyOf = window => /^3p-/i.test(window.id ?? "") ? 1 : 0;
 const compareWindow = (a, b) => familyOf(a) - familyOf(b)
  || (order[a.kind] ?? 3) - (order[b.kind] ?? 3);

 // All limits of one account, grouped under its name.
 const renderAccount = (provider, entry) => {
  const windows = windowsOf(provider).filter(window => Number.isFinite(window.usedPercent));
  if (!windows.length) return null;
  const members = windows.map(window => effective(provider, window))
   .sort((a, b) => compareWindow(a.window, b.window));
  const name = nameOf(provider);
  return jsxs("div", {
   className: "t3-router-account",
   children: [
    jsx("div", {
     className: "t3-router-account-head", "data-active": isActive(provider), title: name,
     children: jsx("span", { children: name })
    }),
    ...members.map((member, i) => renderLimit({
     key: `${member.window.kind}:${member.window.id ?? i}:${i}`,
     label: labelOf(member.window),
     members: [member]
    }, entry, false))
   ]
  }, provider.instanceId);
 };

 const renderProvider = entry => {
  const accounts = providers.filter(provider => provider.driver === entry.driver && provider.enabled !== false
   && (!entry.reportedOnly || windowsOf(provider).length));
  if (!accounts.length) return null;
  let body;
  if (byAccount) {
   body = accounts.map(provider => renderAccount(provider, entry)).filter(Boolean);
  } else {
   const limits = new Map();
   for (const provider of accounts) {
    for (const window of windowsOf(provider)) {
     if (!Number.isFinite(window.usedPercent)) continue;
     const full = `${window.kind}:${window.id}`;
     let key = entry.driver === "codex" && window.id !== "individual" ? window.kind : full;
     if (limits.get(key)?.members.some(member => member.provider === provider)) key = full;
     if (!limits.has(key)) limits.set(key, { key, label: labelOf(window), members: [] });
     limits.get(key).members.push(effective(provider, window));
    }
   }
   const groups = [...limits.values()].sort((a, b) => compareWindow(a.members[0].window, b.members[0].window));
   // The account that resets first comes first, as on T3's page.
   for (const { members } of groups) {
    members.sort((a, b) => (timeOf(a.window) ?? Infinity) - (timeOf(b.window) ?? Infinity) || nameOf(a.provider).localeCompare(nameOf(b.provider)));
   }
   body = groups.map(group => renderLimit(group, entry, accounts.length > 1));
  }
  const silent = accounts.filter(provider => !windowsOf(provider).some(window => Number.isFinite(window.usedPercent)));
  const shared = accounts.filter(provider => accounts.some(other => other !== provider && identityOf(other) === identityOf(provider)));
  return jsxs("fieldset", {
   className: "t3-router-limits", "aria-label": entry.name + " usage",
   // router.css hides the text beside the bars until the pointer is on the card. A click focuses it, which keeps the text.
   tabIndex: 0,
   children: [
    jsxs("legend", { children: [
     Icon ? jsx(Icon, { driverKind: entry.driver, displayName: entry.name, showBadge: false, className: "size-3.5 shrink-0", iconClassName: "size-3.5" }) : null,
     entry.name
    ] }),
    ...body,
    shared.length ? jsx("p", { className: "t3-router-limit-note", children: "Same sign-in: " + shared.map(nameOf).join(", ") }) : null,
    silent.length ? jsx("p", { className: "t3-router-limit-note", children: "Limits unavailable: " + silent.map(nameOf).join(", ") }) : null
   ]
  }, entry.driver);
 };

 const sections = drivers.map(renderProvider).filter(Boolean);
 const orderToggle = jsxs("div", {
  className: "t3-router-limits-order", role: "group", "aria-label": "Order usage limits",
  children: [
   jsx("span", { children: "order" }),
   jsxs("div", {
    children: [
     jsx("button", { type: "button", "aria-pressed": !byAccount, onClick: () => onGroupByChange?.("limit"), children: "by limit" }),
     jsx("button", { type: "button", "aria-pressed": byAccount, onClick: () => onGroupByChange?.("account"), children: "by account" })
    ]
   })
  ]
 }, "order");
 const active = providers.find(isActive);
 const activeShown = active && active.enabled !== false && (active.driver === "codex"
  || ["claudeAgent", "antigravity"].includes(active.driver) && windowsOf(active).length > 0);
 return jsxs(Fragment, {
  children: [
   sections.length ? jsx(Section, { headingId: "all-usage", showHeading: false, title: "Usage limits", children: jsxs(Fragment, { children: [orderToggle, ...sections] }) }, "all") : null,
   activeShown ? null : jsx(NativeUsage, props, "original")
  ]
 });
}
module.exports = AllCodexUsage;
