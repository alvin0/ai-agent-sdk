export function activeTimer(milliseconds: number, expire: () => void) {
  let remaining = milliseconds
  let armed = performance.now()
  let terminal = false
  let timer: ReturnType<typeof setTimeout> | undefined = setTimeout(timeout, milliseconds)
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
        timer = setTimeout(timeout, Math.ceil(remaining))
      }
    },
    dispose() { terminal = true; clearTimeout(timer) },
  }
}
