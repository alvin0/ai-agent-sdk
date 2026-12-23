import type { DefinedAgent } from '../../../packages/core/src/agent/define/definition.ts'
import type { AgentSession, AgentSessionOptions } from '../../../packages/core/src/agent/define/session.ts'
import type { ManagedAgentTeamOptions } from '../../../packages/core/src/agent/team/managed-types.ts'
import type { WorkerGuards, WorkerSetupRequest } from '../../../packages/core/src/internal/rust-host/run-team-wire.ts'
import { attached } from '../../../packages/core/src/internal/rust-host/run-team-catalog.ts'
import { workerSetupHost } from '../../../packages/core/src/internal/rust-host/run-worker-setup.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

type Source = WorkerSetupRequest['select']['key']
type Lead = NonNullable<ManagedAgentTeamOptions['leadSessionOptions']>
const setup = (...args: unknown[]) => requireRustRuntime().coreJsGlue('sessionSetup', args)

export function overlayFacts(source: Source, inherit: boolean, definition: DefinedAgent, config: Partial<AgentSessionOptions>) {
  return setup('overlayFacts', source, inherit, definition, config)
}

export function captureWorkerSetup(options: ManagedAgentTeamOptions, host: AgentSession, receiver: ManagedAgentTeamOptions) {
  return setup('captureWorker', options, host, receiver, workerSetupHost()) as {
    source: Source
    guards(worker: ManagedAgentTeamOptions['workerSessionOptions']): WorkerGuards
  }
}

/** The guards a captured setup compares for one lead and one common hook source. */
export function workerGuards(leadSessionOptions: Lead, lifecycleHooks: ManagedAgentTeamOptions['lifecycleHooks']) {
  const lead = Object.freeze({ id: 'lead' })
  const options = { lead, leadSessionOptions, lifecycleHooks } as unknown as ManagedAgentTeamOptions
  return captureWorkerSetup(options, { definition: lead } as unknown as AgentSession, options).guards
}

export function attachTeamCatalog(
  owner: AgentSession, entries: () => string, execute: (...args: never[]) => unknown, allowed?: readonly string[], progress?: object,
) {
  attached.set(owner, { entries, execute, allowed, progress })
}
