import { teamError } from "./run-team-error.ts"
import { configureProgress, publishProgress } from "./run-team-ports.ts"
import { progressView } from "./run-team-views.ts"
import type { ProgressEngine } from "./run-ports.ts"
import type {
  TeamProgressEvent, TeamProgressHostStopReason, TeamProgressState,
} from "../../agent/team/team-progress.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { runStamp } from "./run-engine-effects.ts"

import type { ProgressCommand, ProgressAction } from "./run-team-wire.ts"
export type { ProgressAction } from "./run-team-wire.ts"
export type { ProgressEngine } from "./run-ports.ts"

/** Rust determines the schedule and payload. The host owns the timer and observers. */
export function teamProgressEffects(engine: ProgressEngine, observers: ReadonlySet<(event: TeamProgressEvent) => void>) {
  let pending: { schedule: number; timer: ReturnType<typeof setTimeout> } | undefined

  function inform(event: TeamProgressEvent, ticket?: number) {
    const value = deepFreeze(event)
    const threw = Array.from(observers).map(notify => {
      try { notify(value); return false } catch { return true }
    })
    resume({ kind: "observed", ticket, threw })
  }

  function resume(command: ProgressCommand): void {
    perform(publishProgress(engine, command))
  }

  function perform(actions: readonly ProgressAction[] | undefined) {
    for (const action of actions ?? []) {
      switch (action.kind) {
        case "arm": {
          if (pending !== undefined) clearTimeout(pending.timer)
          const { schedule, ticket, delayMs } = action
          const timer = setTimeout(() => {
            if (pending?.timer === timer) pending = undefined
            resume({ kind: "timer", ticket })
          }, delayMs)
          pending = { schedule, timer }
          break
        }
        case "disarm":
          if (pending?.schedule === action.schedule) {
            clearTimeout(pending.timer)
            pending = undefined
          }
          if (action.event !== undefined) inform(action.event)
          break
        case "deliver":
          inform(action.event, action.ticket)
          break
      }
    }
  }

  function control(kind: "parse" | "configure", args: unknown) {
    const result = configureProgress(engine, kind, args)
    perform(result.actions ?? undefined)
    if (result.error !== null) throw teamError(result.error)
    return result.value
  }

  return {
    perform,
    parse(args: unknown) { control("parse", args); return args },
    execute(args: unknown) { return control("configure", args) },
    view(): TeamProgressState {
      const stamp = runStamp()
      return progressView(engine.progressView(JSON.stringify([stamp, Date.parse(stamp.at)])))
    },
    stop(reason: TeamProgressHostStopReason | "closed" | "steered") {
      resume({ kind: "stop", reason })
    },
  }
}
