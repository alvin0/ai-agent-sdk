/** Session configuration helpers shared by immediate and queued worker setup. */
import { captureAllow, inheritedAllow } from '../tool/program-grant.ts'
import { cloneAgent, type DefinedAgent } from '../define/definition.ts'
import type { AgentSession, AgentSessionOptions } from '../define/session.ts'
import { History } from '../history/index.ts'
import { completedHistoryPrefix } from './managed-history.ts'
import { inheritedCodeMode } from './managed-capabilities.ts'
import type { ManagedAgentTeamOptions, ResolvedManagedAgentSpawnRequest } from './managed-types.ts'

type ScopedSessionOptions = Awaited<ReturnType<NonNullable<ManagedAgentTeamOptions['workerSessionOptionsFactory']>>>

export function mergeWorkerSessionOptions(
  base: ManagedAgentTeamOptions['workerSessionOptions'], scoped: ScopedSessionOptions | undefined,
): NonNullable<ManagedAgentTeamOptions['workerSessionOptions']> {
  // Omitted scoped values must not erase base tool restrictions or policy hooks.
  return { ...base, ...Object.fromEntries(Object.entries(scoped ?? {}).filter(([, value]) => value !== undefined)) }
}

/** Fork only the completed prefix, using the worker's configured history limits. */
export function forkWorkerHistory(lead: AgentSession, limits: AgentSessionOptions['historyLimits']): History {
  return History.fromSnapshot({ version: 1, entries: completedHistoryPrefix(lead.snapshot().history) }, limits ?? {})
}

export async function workerDefinition(options: ManagedAgentTeamOptions,
  request: ResolvedManagedAgentSpawnRequest): Promise<DefinedAgent> {
  if (options.workerFactory !== undefined) return options.workerFactory(request)
  const template = options.workerTemplate ?? inheritedTemplate(options)
  const specialty = request.specialty === undefined ? '' : ` Your specialization is: ${request.specialty}.`
  return cloneAgent(template, { id: request.name, name: request.name, instructions: template.instructions + specialty })
}

function inheritedTemplate(options: ManagedAgentTeamOptions) {
  const { experimentalCodeMode: _leadCode, ...lead } = options.lead
  const code = inheritedCodeMode(options)
  return {
    ...lead, ...(code === undefined ? {} : { experimentalCodeMode: code }),
    // Clear the source allowlist too, so explicit worker session skills remain usable.
    ...(options.inheritLeadTools === false ? { nativeTools: [], skills: [], skillIds: undefined } : {}),
  }
}

export function roleCode(definition: DefinedAgent, tools: readonly string[],
  available: readonly string[], session: AgentSessionOptions['experimentalCodeMode'],
): NonNullable<AgentSessionOptions['experimentalCodeMode']> {
  const config = definition.experimentalCodeMode
  if (!config || session === false) return false
  const agent = config === true ? {} : config
  const name = agent.toolName ?? 'run_code'
  if (!tools.includes(name)) return false
  const configured = session?.allow ?? agent.allow
  const allow = (configured ? captureAllow(configured) : available)
    .filter(child => child !== name && (typeof child !== 'string' || tools.includes(child)))
  return { ...session, allow: inheritedAllow(allow) }
}
