import { agentPolicy } from "./agent-policy.ts"
import { freezePacket } from './freeze-packet.ts'
import type { TeamProgressState } from '../../agent/team/team-progress.ts'
import type { TeamSnapshot, TeamTimelineEvent } from '../../agent/team/team-timeline.ts'
import type { AgentMessageRecord, AgentTeamEvent, AgentTeamMember } from '../../agent/team/types.ts'
import type { ManagedAgentWorker, ManagedAgentWorkerResult } from '../../agent/team/managed-types.ts'
import type { runStamp } from './run-engine-model.ts'
type Stamp = ReturnType<typeof runStamp>
type ClosedAdmission = Extract<TeamTimelineEvent, { kind: 'spawn-rejected' }>
type ProgressView = Omit<TeamProgressState, 'nextAt'> & { nextAtMs?: number }
export function messagesView(packet: string): readonly AgentMessageRecord[] {
  return freezePacket(JSON.parse(packet) as AgentMessageRecord[])
}
export function workersView(packet: string): readonly ManagedAgentWorker[] {
  return freezePacket(JSON.parse(packet) as ManagedAgentWorker[])
}
export function membersView(packet: string): readonly AgentTeamMember[] {
  return freezePacket(JSON.parse(packet) as AgentTeamMember[])
}
type FinalViews = Record<'timeline' | 'members' | 'messages', string>
/** `ended` replaces `views` when the disposal is over. */
export interface TerminalTeam { workers: string; views: FinalViews; ended: FinalViews
  closed: AgentTeamEvent[] | null; rejection: ClosedAdmission | undefined; progress: TeamProgressState }
export function terminalView(packet: string): TerminalTeam {
  const [progress, timeline, members, messages, closed, ended, workers, rejections] = packet.split('\n', 8)
  return {
    progress: freezePacket(JSON.parse(progress!) as TeamProgressState),
    workers: workers!,
    views: { timeline: timeline!, members: members!, messages: messages! },
    ended: { timeline: ended!, members: '[]', messages: '[]' },
    closed: JSON.parse(closed!) as AgentTeamEvent[] | null,
    rejection: rejections === undefined ? undefined : JSON.parse(rejections) as ClosedAdmission,
  }
}
export function workerResult(packet: string) {
  const result = JSON.parse(packet) as ManagedAgentWorkerResult | null
  return result === null ? undefined : freezePacket(result)
}
export function timelineView(packet: string, rejection: ClosedAdmission | undefined, opened: Stamp,
  stamp: Stamp): TeamSnapshot {
  const timeline = JSON.parse(packet) as TeamSnapshot
  const view = agentPolicy<{ sequence: number; elapsedMs: number }>("teamPortFacadeTimeline", {
    clock: [opened.monotonicMs, stamp.monotonicMs, timeline.sequence], next: rejection?.sequence,
  })
  return freezePacket({ ...timeline, sequence: view.sequence, occurredAt: stamp.at, elapsedMs: view.elapsedMs })
}
export function rejectedSpawnView(row: ClosedAdmission, request: { name?: string | undefined }, opened: Stamp,
  stamp: Stamp) {
  const name = request?.name
  const { member, elapsedMs, next } = agentPolicy<{ member: string; elapsedMs: number;
    next: number }>("teamPortFacadeTimeline", {
    clock: [opened.monotonicMs, stamp.monotonicMs, row.sequence], reject: true,
    name: typeof name === "string" ? name : { type: typeof name },
  })
  return { event: freezePacket({ ...row, member, occurredAt: stamp.at, elapsedMs }), next }
}
export function progressView(packet: string): TeamProgressState {
  const { nextAtMs, ...state } = JSON.parse(packet) as ProgressView
  return freezePacket({ ...state,
    ...(nextAtMs === undefined ? {} : { nextAt: new Date(nextAtMs).toISOString() }),
  })
}
