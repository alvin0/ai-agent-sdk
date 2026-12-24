import { toolFlow } from "./tool-host-contract.ts"

export function activeTimer(milliseconds: number, expire: () => void) {
  const state = { remaining: milliseconds, armed: performance.now(), terminal: false, timeout,
    timer: undefined as ReturnType<typeof setTimeout> | undefined }
  state.timer = setTimeout(timeout, milliseconds)
  function timeout() { state.terminal = true; expire() }
  return {
    wait(waiting: boolean) { toolFlow("timerWait", state, waiting) },
    dispose() { state.terminal = true; clearTimeout(state.timer) },
  }
}
