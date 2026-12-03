import type { ToolExecutionMode } from '../tool/definition.ts'

export const scheduleModes = { unprepared: 0, exclusive: 1, parallel: 2 } as const
export const scheduleActions = { done: 0, prepare: 1, exclusive: 2, parallel: 3, commit: 4 } as const

type ScheduleMode = typeof scheduleModes[keyof typeof scheduleModes]

export type ScheduleDecision = (mode: ScheduleMode, started: number, remaining: number, limit: number) => number

export function scheduleMode(mode: ToolExecutionMode): ScheduleMode {
  return scheduleModes[mode]
}

/** Compatibility for a host where neither compiled backend can be loaded. */
export const compatibilityScheduleAction: ScheduleDecision = (mode, started, remaining, limit) => {
  if (started > 0 && (remaining === 0 || started >= limit || mode === scheduleModes.exclusive)) {
    return scheduleActions.commit
  }
  if (remaining === 0) return scheduleActions.done
  if (mode === scheduleModes.unprepared) return scheduleActions.prepare
  return mode === scheduleModes.exclusive ? scheduleActions.exclusive : scheduleActions.parallel
}
