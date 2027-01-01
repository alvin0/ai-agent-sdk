import { deadlineTimer } from "./run-abort-scope.ts"
export function activeTimer(milliseconds: number, expire: () => void, unref?: boolean) {
  const schedule = unref ? deadlineTimer : setTimeout
  let remaining = milliseconds
  let armed = performance.now()
  let terminal = false
  let timer: ReturnType<typeof setTimeout> | undefined = schedule(timeout, milliseconds)
  function timeout() { terminal = true; expire() }
  return {
    wait(waiting: boolean) {
      if (terminal) return
      if (waiting && timer !== undefined) {
        clearTimeout(timer)
        timer = undefined
        remaining = Math.max(0, remaining - (performance.now() - armed))
      } else if (!waiting && timer === undefined) {
        armed = performance.now()
        timer = schedule(timeout, Math.ceil(remaining))
      }
    },
    dispose() { terminal = true; clearTimeout(timer) },
  }
}
