import { sessionDiagnostics, hostError } from "../../internal/rust-host/session-bindings.ts"
import { createRuntimeSession } from "./session-value.ts"
import type { BoundRuntimeAgentDefinition } from "./definition.ts"
import type { RuntimeAgentHost } from "./session-host.ts"
import type { RuntimeAgent, RuntimeAgentSession, RuntimeAgentSessionOptions } from "./types.ts"
import type { AgentTeamMemberOptions } from "../../agent/define/session-contract.ts"
import { assertSessionIdentity } from "./session-configuration.ts"

import type { TeamSessionPort } from "../../agent/team/contracts.ts"

type Attachment = { readonly team: AgentTeamMemberOptions; readonly ownerSignal: AbortSignal }
type PreparedTeamMember = (attachment: Attachment) => {
  readonly view: RuntimeAgentSession & { closeForTeam(): Promise<void> }
  readonly port: TeamSessionPort
}
type Binding = { host: RuntimeAgentHost; definition: BoundRuntimeAgentDefinition }

const bindings = new WeakMap<RuntimeAgent, Binding>()

export function createRuntimeAgent(host: RuntimeAgentHost, definition: BoundRuntimeAgentDefinition): RuntimeAgent {
  const oneShot = () => createRuntimeSession(host, definition, {}, { oneShot: true })
  const agent: RuntimeAgent = {
    model: definition.model,
    generate: (input, options) => oneShot().run(input, options),
    stream: (input, options) => oneShot().stream(input, options),
    createSession: options => createRuntimeSession(host, definition, options),
    resumeSession: (snapshot, options) => createRuntimeSession(host, definition, options, { snapshot }),
  }
  bindings.set(agent, { host, definition })
  return Object.freeze(agent)
}

export function runtimeOwnsAgent(host: RuntimeAgentHost, agent: unknown): agent is RuntimeAgent {
  return bindings.get(agent as RuntimeAgent)?.host === host
}

export function preflightRuntimeTeamMember(host: RuntimeAgentHost, agent: RuntimeAgent,
  options: RuntimeAgentSessionOptions, additionalToolNames: readonly string[]): PreparedTeamMember {
  const binding = bindings.get(agent)
  if (binding?.host !== host) throw hostError(sessionDiagnostics().ownership)
  const { definition } = binding
  assertSessionIdentity(definition, options, additionalToolNames)
  return ({ team, ownerSignal }: Attachment) => {
    const view = createRuntimeSession(host, definition, options, { team, ownerSignal, preparedTeamOptions: options })
    return Object.freeze({ view, port: view.teamPort })
  }
}
