// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

import type { AgentTeam } from './team.ts'
import type { TeamInternals } from './team-internal.ts'
import type { LocalMemberRuntime } from './team-runtime-types.ts'
export interface TeamToolsHost {
  /** Default wait_agents budget; undefined waits until targets settle. */
  readonly waitTimeoutMs: number | undefined;
  readonly minWaitTimeoutMs: number;
  assertActive(): void;
  retainedResult(name: string): import('./types.ts').AgentTeamMember | undefined;
  takeResults: TeamInternals['takeResults'];
  captureResults: TeamInternals['captureResults'];
  members: AgentTeam['members'];
  sendMessage: AgentTeam['sendMessage'];
  followup: AgentTeam['followup'];
  beginWait: AgentTeam['beginWait'];
  whenIdle: AgentTeam['whenIdle'];
  member(name: string): LocalMemberRuntime | undefined;
}
