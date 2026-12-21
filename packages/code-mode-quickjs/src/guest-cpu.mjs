import process from 'node:process'
import { performance } from 'node:perf_hooks'

// Use worker-thread CPU accounting where available. Process-wide CPU includes
// unrelated work, and wall time includes time when the worker was descheduled.
function cpuClock() {
  if (typeof process.threadCpuUsage !== 'function') return performance.now()
  const usage = process.threadCpuUsage()
  return (usage.user + usage.system) / 1_000
}

export function guestCpuBudget(ms) {
  let used = 0
  let started = 0
  let excluded = 0
  return {
    interrupted: () => used + cpuClock() - started - excluded > ms,
    run(work) {
      started = cpuClock()
      excluded = 0
      try { return work() } finally { used += cpuClock() - started - excluded }
    },
    outside(work) {
      const waiting = cpuClock()
      try { return work() } finally { excluded += cpuClock() - waiting }
    },
  }
}
