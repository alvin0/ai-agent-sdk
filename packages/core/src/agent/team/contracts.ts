// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

/** Inward structural contracts shared by sessions and the team control plane. */

import type { UserMessage } from '../../message/index.ts'
import type { AgentRunEvent } from '../mode/run-agent.ts'
import type { ToolDefinition } from '../tool/definition.ts'
import type { ToolCatalog } from '../tool/registry.ts'
/**
 * How much of the team tool set one member may use.
 *
 * `full` is every verb. `reporting` withholds the two that BLOCK or DELEGATE —
 * `wait_agents` and `followup_task` — leaving discovery, result reads and quiet messaging.
 *
 * The distinction exists because an agent created to carry out one bounded task
 * needs a stopping point, and the coordination verbs take it away: given them,
 * a worker that wants guidance messages a peer and then waits, so its run ends
 * only when something cancels it. Whoever is orchestrating keeps those verbs.
 */
export type TeamToolAccess = 'full' | 'reporting'

/** Team-owned metadata applied while attaching one local session. */
export interface TeamMemberAttachmentOptions {
  readonly name?: string;
  readonly description?: string;
  readonly instructions?: string;
  readonly role?: 'lead' | 'peer';
  /** `false` attaches no team tools; a {@link TeamToolAccess} narrows them. */
  readonly tools?: boolean | TeamToolAccess;
}

/**
 * The smallest session surface required by local team orchestration.
 *
 * `AgentSession` satisfies this interface structurally. Keeping the concrete
 * class out of the control plane prevents definition/session ownership from
 * pointing back out to the team implementation.
 */
export interface TeamSessionPort {
  readonly definition: {
    readonly id: string;
  };
  readonly conversationId: string;
  readonly isRunning: boolean;
  inject(input: UserMessage): number;
  whenIdle(signal?: AbortSignal): Promise<void>;
  /**
   * Optional: whether anything still awaits an answer. A session that answers
   * input queued during its own run reports false, and the wake-up skips it.
   */
  hasUnansweredInput?(): boolean;
  /** Terminal result of a host-owned run that may already have answered a wake. */
  lastOutcome?(): import('../mode/run-agent.ts').AgentRunOutcome | undefined;
  runPending(invocation?: {
    readonly signal?: AbortSignal;
    readonly onEvent?: (event: AgentRunEvent) => void | Promise<void>;
  }): Promise<unknown>;
}

/** Session-facing surface of a team control plane. */
export interface TeamPort {
  /** Runtime invocation lifetime, including consumer cancellation; never the shorter step signal. */
  observeInvocation?(sender: string, signal: AbortSignal): void;
  attach(session: TeamSessionPort, options?: TeamMemberAttachmentOptions): void;
  toolsFor(sender: string, access?: TeamToolAccess): readonly ToolDefinition<any>[];
  instructionsFor(name: string): string;
  /** Optional live projection; must apply the same visibility to schemas and dispatch. */
  filterCatalog?(sender: string, catalog: ToolCatalog): ToolCatalog;
}
