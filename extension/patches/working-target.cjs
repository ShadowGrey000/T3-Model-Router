// Serialized into ChatView by thread-ui.cjs. All inputs come from this chat's
// projection and its rollback-filtered child shells, never a saved router plan.
function routerWorkingTarget({ runtime, selection, effort, providers, runs, agents, shells }, effortLabel) {
  const active = status => ['preparing', 'starting', 'running', 'waiting'].includes(status);
  const run = runs.findLast(r => active(r.status) && (!runtime?.activeRunId || r.id === runtime.activeRunId));
  const children = new Map(shells.map(shell => [shell.id, shell]));
  let current;
  for (const agent of agents) {
    if (agent.parked || !['pending', 'running', 'waiting'].includes(agent.status)) continue;
    const shell = children.get(agent.childThreadId);
    const status = shell?.activityRunStatus ?? shell?.status;
    if (status && !active(status) && !['queued', 'idle'].includes(status)) continue;
    // Nightly timestamps are Effect DateTime.Utc values. Prefer real work over
    // pending dispatches and use the latest start to break ties.
    const state = active(status) ? status : agent.status;
    const rank = state === 'running' ? 3 : state === 'waiting' ? 2 : 1;
    const start = shell?.activityRunStartedAt ?? agent.startedAt ?? agent.updatedAt;
    const time = start?.epochMilliseconds ?? 0;
    if (!current || rank > current.rank || (rank === current.rank && time >= current.time)) {
      current = { agent, shell, rank, time };
    }
  }

  const { agent, shell } = current ?? {};
  const selected = agent ? shell?.modelSelection ?? agent.modelSelection : run?.modelSelection ?? selection;
  const instance = agent
    ? shell?.providerInstanceId ?? selected?.instanceId ?? agent.providerInstanceId
    : run?.providerInstanceId ?? runtime?.providerInstanceId ?? selected?.instanceId;
  const provider = providers.find(p => p.instanceId === instance);
  // During a rotation the runtime can still describe the previous account.
  const runtimeModel = (!runtime?.providerInstanceId || runtime.providerInstanceId === instance) && runtime?.model;
  const model = agent
    ? agent.executedModel || selected?.model || agent.model
    : runtimeModel || (instance === selected?.instanceId && selected?.model);
  const descriptors = provider?.models?.find(m => m.slug === model)?.capabilities?.optionDescriptors;
  const matches = choice => choice && instance === choice.instanceId && model === choice.model;
  let level = matches(selected) ? effortLabel(selected, descriptors) : null;
  // Compact shells can omit options. Keep fallbacks within the same assignment.
  if (!level && agent && matches(agent.modelSelection)) level = effortLabel(agent.modelSelection, descriptors);
  if (!level && !agent && matches(selection)) level = effort;
  // With no explicit choice, the model's own default runs.
  const usual = descriptors?.find(d => ['effort', 'reasoningEffort'].includes(d.id))?.options?.find(o => o.isDefault)?.label;
  // T3 uses this name while no account can be used.
  const account = provider?.displayName || (instance === 't3code_no_provider' ? '' : instance);
  return { provider, account, model: model || '', effort: level || usual || '', running: Boolean(agent || run), taskId: agent?.id, label: [model, level, account].filter(Boolean).join(' · ') };
}

module.exports = routerWorkingTarget;
