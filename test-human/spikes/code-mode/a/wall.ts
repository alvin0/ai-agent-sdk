// A session-local side channel owned jointly by the broker and this single program.
export class HumanWait extends EventTarget {
  async during<T>(operation: () => Promise<T>) {
    this.dispatchEvent(new Event('pause'))
    try { return await operation() }
    finally { this.dispatchEvent(new Event('resume')) }
  }
}

export function startWallClock(ms: number, expired: () => void, wait?: HumanWait) {
  let remaining = ms
  let start = performance.now()
  let timer = setTimeout(expired, remaining)
  const pause = () => {
    clearTimeout(timer)
    remaining -= performance.now() - start
  }
  const resume = () => {
    start = performance.now()
    timer = setTimeout(expired, Math.max(0, remaining))
  }
  wait?.addEventListener('pause', pause)
  wait?.addEventListener('resume', resume)
  return () => {
    clearTimeout(timer)
    wait?.removeEventListener('pause', pause)
    wait?.removeEventListener('resume', resume)
  }
}
