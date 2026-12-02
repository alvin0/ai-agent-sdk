import type { CodeModeRequest } from '@alvin0/ai-agent-sdk-code-mode'

export function wallTimer(request: CodeModeRequest, expire: () => void): () => void {
  let remaining = request.limits.wallMs
  let started = performance.now()
  let timer: ReturnType<typeof setTimeout> | undefined = setTimeout(expire, remaining)
  const unsubscribe = request.waits?.(waiting => {
    if (waiting && timer !== undefined) {
      clearTimeout(timer)
      timer = undefined
      remaining -= performance.now() - started
      if (remaining <= 0) timer = setTimeout(expire, 0)
    } else if (!waiting && timer === undefined) {
      started = performance.now()
      timer = setTimeout(expire, remaining)
    }
  })
  return () => { clearTimeout(timer); unsubscribe?.() }
}
