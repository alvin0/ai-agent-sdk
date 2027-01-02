import { ChildProcess } from 'node:child_process'
import { channel } from 'node:diagnostics_channel'
import { readFileSync } from 'node:fs'
import { relative } from 'node:path'
import { BaseSequencer, type TestSpecification } from 'vitest/node'
import type { Reporter } from 'vitest/reporters'
import { fatalReports } from './worker-report.mts'

interface Exit {
  code: number | null
  signal: NodeJS.Signals | null
}

function paths(log: string | undefined): Map<string, number> {
  const workers = new Map<string, number>()
  if (!log) return workers
  try {
    for (const line of readFileSync(log + '.workers', 'utf8').split('\n')) {
      if (!line) continue
      const { file, pid } = JSON.parse(line) as { file: string, pid: number }
      workers.set(file, pid)
    }
  } catch {
    // A fork may die before setup, or while writing its last entry.
  }
  return workers
}

function moduleName(file: string) {
  const path = relative(process.cwd(), file)
  return path.startsWith('..') ? '<external module>' : path
}

// Vitest reports "Worker exited unexpectedly" without the file name. A normal
// fork can also exit on SIGTERM after reporting. Only diagnose missing results.
export function workerResults(): { reporter: Reporter, sequencer: typeof BaseSequencer } {
  const missing = new Set<string>()
  const exits = new Map<number, Exit>()
  const children = channel('child_process')
  function started(message: unknown) {
    const child = (message as { process?: unknown }).process
    if (!(child instanceof ChildProcess)) return
    child.once('exit', (code, signal) => {
      if (child.pid !== undefined) exits.set(child.pid, { code, signal })
    })
  }
  function expectResults(specs: readonly TestSpecification[]) {
    missing.clear()
    for (const spec of specs) missing.add(spec.moduleId)
  }
  // onTestRunStart sees every file, before Vitest selects the shard. Record
  // the actual selection before starting workers, even if setup never runs.
  class WorkerSequencer extends BaseSequencer {
    override async shard(files: TestSpecification[]) {
      const selected = await super.shard(files)
      expectResults(selected)
      return selected
    }
  }
  const reporter: Reporter = {
    onTestRunStart(specs) {
      expectResults(specs)
      children.subscribe(started)
    },
    onTestModuleEnd(module) {
      missing.delete(module.moduleId)
    },
    onTestRunEnd() {
      children.unsubscribe(started)
      if (missing.size === 0) return
      const log = process.env.SDK_TEST_RUST_DISPATCH
      const workers = paths(log)
      const reports = fatalReports(log)
      for (const file of missing) {
        const pid = workers.get(file)
        const ended = pid === undefined ? undefined : exits.get(pid)
        const status = ended ? ` exit=${ended.code} signal=${ended.signal}` : ''
        const worker = pid === undefined ? '' : ` pid=${pid}`
        console.error(`FAIL ${moduleName(file)} no Vitest result${worker}${status}`)
        if (pid !== undefined && reports.has(pid)) {
          console.error(reports.get(pid))
          reports.delete(pid)
        }
      }
      for (const [pid, report] of reports) console.error(`FAIL worker pid=${pid} before setup`, report)
      process.exitCode ||= 1
    },
  }
  return { reporter, sequencer: WorkerSequencer }
}
