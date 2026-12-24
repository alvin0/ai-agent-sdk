// BEGIN @generated public types
/** Composition root for teams made from pre-defined, long-lived agents. */

import type { ModelRegistry } from '../../runtime/index.ts'
import type { DefinedAgent } from '../define/definition.ts'
import type { AgentInput, AgentInvocationOptions, AgentResponse, AgentSession,
  AgentSessionOptions } from '../define/session.ts'
// END @generated public types
import { composeTeam } from '../../internal/rust-host/team-composition.ts'
// BEGIN @generated public types
import type { AgentTeam } from './team.ts'
import type { AgentTeamOptions } from './types.ts'
type DetachedSessionOptions = Omit<AgentSessionOptions, 'registry' | 'team'>

export interface DefinedAgentTeamMemberInput {
  readonly agent: DefinedAgent;
  /** Model-facing team address; defaults to agent.id. */
  readonly name?: string;
  readonly description?: string;
  readonly collaborationInstructions?: string;
  readonly role?: 'lead' | 'peer';
  readonly tools?: boolean;
  /** Override the shared registry for this member. */
  readonly registry?: ModelRegistry;
  readonly sessionOptions?: DetachedSessionOptions;
}

export interface DefinedAgentTeamOptions {
  readonly registry: ModelRegistry;
  readonly members: readonly DefinedAgentTeamMemberInput[];
  readonly team?: AgentTeam | AgentTeamOptions;
  readonly sessionOptions?: DetachedSessionOptions;
}
// END @generated public types

/**
 * A stable graph of agent definitions instantiated as connected sessions.
 * Remote A2A peers can be added later through the exposed AgentTeam.
 */
export class DefinedAgentTeam {
  readonly team: AgentTeam
  private readonly binding: ReturnType<typeof composeTeam>
  constructor(options: DefinedAgentTeamOptions) {
    this.binding = composeTeam(options)
    this.team = this.binding.team
  }
  /** Resolve one connected local session by its exact team address. */
  session(name: string): AgentSession { return this.binding.session(name) }
  /** Run one member without bypassing its persistent team session. */
  async run(name: string, input: AgentInput, invocation: AgentInvocationOptions = {}): Promise<AgentResponse> {
    return this.session(name).run(input, invocation)
  }
  /** Detached list of locally composed session addresses. */
  sessionNames(): readonly string[] { return Object.freeze([...this.binding.sessions.keys()]) }
}
export function createDefinedAgentTeam(options: DefinedAgentTeamOptions): DefinedAgentTeam {
  return new DefinedAgentTeam(options)
}