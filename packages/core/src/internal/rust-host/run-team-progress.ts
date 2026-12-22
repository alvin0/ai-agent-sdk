import { teamError } from "./run-team-error.ts"
import { configureProgress, publishProgress } from "./run-team-ports.ts"
import { progressView } from "./run-team-views.ts"
import type { ProgressEngine } from "./run-ports.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { runStamp } from "./run-engine-effects.ts"
export type { ProgressAction } from "./run-team-wire.ts"
export type { ProgressEngine } from "./run-ports.ts"

export const progressHost = {
  teamError, configureProgress, publishProgress,
  readProgress(engine: ProgressEngine) {
    const stamp = runStamp()
    return progressView(engine.progressView(JSON.stringify([stamp, Date.parse(stamp.at)])))
  },
  notifyProgress(event: object, observers: Set<(value: object) => void>) {
    const value = deepFreeze(event)
    return Array.from(observers).map(notify => {
      try { notify(value); return false } catch { return true }
    })
  },
  armProgress(delay: number, fire: (timer: ReturnType<typeof setTimeout>) => void) {
    const timer = setTimeout(() => fire(timer), delay)
    return timer
  },
  clearProgress(timer: ReturnType<typeof setTimeout>) { clearTimeout(timer) },
}
