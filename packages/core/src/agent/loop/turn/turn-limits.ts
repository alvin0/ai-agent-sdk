import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'

export function turnStepsAvailable(reasonAllowsWork: boolean, steps: number, limit: number, aborted: boolean): boolean {
  const runtime = getRustRuntime()
  return runtime === undefined
    ? reasonAllowsWork && steps < limit && !aborted
    : runtime.turnStepsAvailable(reasonAllowsWork, steps, limit, aborted)
}
