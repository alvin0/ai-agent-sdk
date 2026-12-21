/** A real host deadline, paused only during a nested human capability. */
export function activeTimer(milliseconds: number, expire: () => void) {
  let remaining = milliseconds
  let armed = performance.now()
  let terminal = false
  function timeout() {
    terminal = true
    expire()
  }
  let timer: ReturnType<typeof setTimeout> | undefined = setTimeout(timeout, milliseconds)
  return {
    wait(waiting: boolean) {
      if (terminal) return
      if (waiting && timer !== undefined) {
        clearTimeout(timer)
        timer = undefined
        remaining = Math.max(0, remaining - (performance.now() - armed))
      } else if (!waiting && timer === undefined) {
        armed = performance.now()
        timer = setTimeout(timeout, Math.ceil(remaining))
      }
    },
    dispose() {
      terminal = true
      clearTimeout(timer)
    },
  }
}
