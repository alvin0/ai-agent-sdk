/** Worker application tools are inherited separately from parent-bound coordination tools. */
import type { DefinedAgent } from '../define/definition.ts'
import type { LifecycleHooksConfig } from '../hooks/registry.ts'
import type { HooksConfig } from '../hooks/types.ts'
import type { ToolDefinition } from '../tool/definition.ts'
import { ToolRegistry, type ToolCatalog } from '../tool/registry.ts'
import { AGENT_CONTROL_TOOLS } from '../mode/control-tools.ts'
import { TEAM_TOOL_NAMES } from './common.ts'
import type { ManagedAgentRole, ManagedAgentTeamOptions } from './managed-types.ts'

type DepthOptions = Pick<ManagedAgentTeamOptions, 'depth' | 'maxDepth'>

export function managedDepth(options: DepthOptions): { depth: number; maxDepth: number } {
  const depth = options.depth ?? 0
  const maxDepth = options.maxDepth ?? 1
  for (const [name, value] of Object.entries({ depth, maxDepth })) {
    if (!Number.isSafeInteger(value) || value < 0) throw new TypeError(`${name} must be a non-negative integer`)
  }
  return { depth, maxDepth }
}

export function atManagedDepthLimit(options: DepthOptions, child = false): boolean {
  const { depth, maxDepth } = managedDepth(options)
  return depth + Number(child) >= maxDepth
}

/** Apply the same spawn guard to any model-facing control or application tool list. */
export function filterToolsByDepth<T extends { readonly name: string }>(
  tools: readonly T[], options: DepthOptions, child = false,
): readonly T[] {
  return atManagedDepthLimit(options, child)
    ? tools.filter(tool => tool.name !== 'spawn_agent' && tool.name !== 'spawn_agents') : tools
}

export function toolDefinitions(
  tools: ToolCatalog | readonly ToolDefinition<any>[] | undefined,
): readonly ToolDefinition<any>[] {
  if (tools === undefined) return []
  return 'names' in tools
    ? tools.names().map(name => tools.get(name)).filter((tool): tool is ToolDefinition => tool !== undefined)
    : tools
}

/** Host-supplied worker tools replace inherited lead tools and a template/factory agent's own tools.
 * A role is only an intersection, never a tool supplier. */
export function managedWorkerTools(
  options: ManagedAgentTeamOptions, definition: DefinedAgent,
  supplied: ManagedAgentTeamOptions['workerSessionOptions'], role: ManagedAgentRole | undefined,
): ToolRegistry {
  const override = supplied?.tools
  const candidates = override === undefined
    ? defaultWorkerTools(options, definition, supplied)
    : toolDefinitions(override)
  const allowed = role?.tools === undefined ? undefined : new Set(role.tools)
  const registry = new ToolRegistry()
  const unique = new Map(candidates.map(tool => [tool.name, tool]))
  for (const tool of filterToolsByDepth([...unique.values()], options, true)) {
    if (allowed !== undefined && !allowed.has(tool.name)) continue
    registry.register(tool)
  }
  return registry
}

function defaultWorkerTools(
  options: ManagedAgentTeamOptions, definition: DefinedAgent,
  supplied: ManagedAgentTeamOptions['workerSessionOptions'],
): readonly ToolDefinition<any>[] {
  if (suppliesOwnWorker(options)) return definition.tools
  return checkedInheritedTools(options, supplied)
}

function suppliesOwnWorker(options: ManagedAgentTeamOptions): boolean {
  return options.workerFactory !== undefined || options.workerTemplate !== undefined
}

/** Static configuration that would refuse every generated worker fails at construction, not at first spawn. */
export function assertWorkerToolInheritance(options: ManagedAgentTeamOptions): void {
  if (suppliesOwnWorker(options) || options.workerSessionOptionsFactory !== undefined
    || options.workerSessionOptions?.tools !== undefined) return
  checkedInheritedTools(options, options.workerSessionOptions)
}

function checkedInheritedTools(options: ManagedAgentTeamOptions,
  supplied: ManagedAgentTeamOptions['workerSessionOptions']): readonly ToolDefinition<any>[] {
  if (options.inheritLeadTools === false) return []
  const excluded = new Set<string>([
    ...Object.values(TEAM_TOOL_NAMES), ...Object.values(AGENT_CONTROL_TOOLS),
    'spawn_agent', 'spawn_agents', 'close_agent', 'send_input', 'wait_agents', 'get_agent_result',
    'progress_updates', 'request_user_input_async', 'ask_user', ...options.leadOnlyTools ?? [],
  ])
  const tools = [...options.lead.tools, ...toolDefinitions(options.leadSessionOptions?.tools)]
    .filter(tool => !excluded.has(tool.name) && tool.awaitsPerson !== true)
  if (tools.length || (supplied?.experimentalCodeMode !== false && inheritedCodeMode(options))) {
    assertInheritedToolSafeguards(options, supplied)
  }
  return tools
}

export function inheritedCodeMode(options: ManagedAgentTeamOptions) {
  const config = options.lead.experimentalCodeMode
  if (!config || options.inheritLeadTools === false) return undefined
  const name = config === true ? 'run_code' : config.toolName ?? 'run_code'
  return options.leadOnlyTools?.includes(name) ? undefined : config
}

function hookSources(config?: LifecycleHooksConfig): readonly HooksConfig[] {
  if (config === undefined) return []
  return Array.isArray(config) ? config : [config as HooksConfig]
}

function hasToolGate(config: HooksConfig): boolean {
  return [config.PreToolUse, config.PermissionRequest, config.PostToolUse, config.PostToolBatch]
    .some(registrations => registrations?.some(hook => !hook.async))
}

/** Refuse automatic sharing of guarded tools unless the host explicitly shares the same safeguards. */
function assertInheritedToolSafeguards(
  options: ManagedAgentTeamOptions, supplied: ManagedAgentTeamOptions['workerSessionOptions'],
): void {
  const lead = options.leadSessionOptions ?? {}
  const worker = supplied ?? {}
  const missing = []
  if (lead.interceptors?.length && worker.interceptors !== lead.interceptors) missing.push('interceptors')
  if (lead.approvals !== undefined && worker.approvals !== lead.approvals) missing.push('approvals')
  const workerHooks = [...hookSources(options.lifecycleHooks), ...hookSources(worker.lifecycleHooks)]
  if (hookSources(lead.lifecycleHooks).some(source => hasToolGate(source) && !workerHooks.includes(source))) {
    missing.push('tool lifecycle hooks')
  }
  if (missing.length === 0) return
  throw new Error(`managed worker tool inheritance requires the lead's same ${missing.join(' and ')}; `
    + 'configure those workerSessionOptions explicitly, set inheritLeadTools: false, '
    + 'or supply worker tools/template/factory with its own policy')
}

export function managedWorkerInstructions(
  name: string, role: ManagedAgentRole | undefined,
): string {
  return [
    `You are managed worker '${name}'. Focus on your assigned task; the parent coordinates the overall work.`,
    'You share the workspace with others. Do not revert others\' edits. Stay within your assigned write scope. '
    + 'If no write scope is assigned, do not edit files; report proposed changes.',
    'Verify your work with appropriate checks. Return a concise report with the result, changed files, '
    + 'verification evidence, and remaining risks, respecting the requested output format.',
    'If blocked, report the blocker and what you tried instead of guessing. '
    + 'Your terminal result is delivered automatically; a message update does not replace it.',
    ...(role === undefined ? [] : [`Role '${role.name}': ${role.instructions ?? role.description}`]),
    'Keep inter-worker coordination in the parent.',
  ].join(' ')
}
