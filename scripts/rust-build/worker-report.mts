import { readFileSync, readdirSync } from 'node:fs'
import { dirname, join } from 'node:path'

type Native = { pc?: string, symbol?: string }
interface Report {
  header?: { trigger?: string, [key: string]: unknown }
  javascriptHeap?: Record<string, unknown>
  javascriptStack?: { stack?: string[], message?: string }
  nativeStack?: Native[]
  [key: string]: unknown
}

const counters = [
  'totalMemory', 'executableMemory', 'totalCommittedMemory', 'availableMemory', 'usedMemory', 'memoryLimit',
  'mallocedMemory', 'peakMallocedMemory', 'externalMemory', 'totalGlobalHandlesMemory', 'usedGlobalHandlesMemory',
  'nativeContextCount', 'detachedContextCount',
]

// Never print a whole report or a raw frame. These can include arguments,
// environment, user paths and application data, even for a test process.
function javascript(frame: string): string {
  const name = /^\s*at ([\w.$<>]+) \(/.exec(frame)?.[1]
  const site = /(?:^|[\\/ (])([\w.-]+:\d+:\d+)\)?$/.exec(frame)?.[1]
  return name ? `${name} (${site ?? '?'})` : site ?? '?'
}

function native(frame: Native): string {
  const symbol = /^[a-zA-Z_][\w:$~.]+(?=\(|\s|$)/.exec(frame.symbol ?? '')?.[0]
  const address = /^0x[\da-f]+$/i.test(frame.pc ?? '') ? frame.pc : undefined
  return [address, symbol].filter(Boolean).join(' ') || '?'
}

export function workerSummary(report: Report): string {
  const trigger = report.header?.trigger
  const reason = ['FatalError', 'Signal', 'API', 'Exception'].find(value => value === trigger) ?? 'unknown'
  const heap = counters.flatMap(key => {
    const number = report.javascriptHeap?.[key]
    return typeof number === 'number' ? [`${key}=${number}`] : []
  })
  const js = report.javascriptStack?.stack ?? []
  const frames = report.nativeStack ?? []
  return [
    `trigger=${reason} heap ${heap.join(' ')}`,
    ...js.slice(0, 20).map(line => '  JS ' + javascript(line).slice(0, 200)),
    ...frames.slice(0, 20).map(line => '  native ' + native(line).slice(0, 200)),
  ].join('\n')
}

export function reportFlags(log: string | undefined): string[] {
  if (!log) return []
  const supported = ['--report-exclude-env', '--report-exclude-network']
    .filter(flag => process.allowedNodeEnvironmentFlags.has(flag))
  return ['--report-on-fatalerror', '--report-directory=' + dirname(log), ...supported]
}

export function fatalReports(log: string | undefined): Map<number, string> {
  const reports = new Map<number, string>()
  if (!log) return reports
  const dir = dirname(log)
  for (const file of readdirSync(dir)) {
    const match = /^report\.\d+\.\d+\.(\d+)\.\d+\.\d+\.json$/.exec(file)
    if (!match) continue
    const pid = Number(match[1])
    try {
      const report = JSON.parse(readFileSync(join(dir, file), 'utf8')) as Report
      reports.set(pid, workerSummary(report))
    } catch {
      reports.set(pid, 'incomplete worker report')
    }
  }
  return reports
}
