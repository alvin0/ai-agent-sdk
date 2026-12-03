import { getRustRuntime, type RustRuntime } from '../internal/rust-runtime/index.ts'

export const coverageByCode = ['missing', 'partial', 'complete', 'not-applicable', 'estimated'] as const
export const CoverageFact = { dispatched: 1, allComplete: 2, reported: 4, estimated: 8 } as const
const installed = new WeakMap<RustRuntime, Uint8Array>()

export function decideUsageCoverage(facts: number): typeof coverageByCode[number] {
  const runtime = getRustRuntime()
  if (runtime === undefined) return compatibilityCoverage(facts)
  let table = installed.get(runtime)
  if (table === undefined) {
    table = runtime.usageCoverageDecisions()
    installed.set(runtime, table)
  }
  return coverageByCode[table[facts]!]!
}

function compatibilityCoverage(facts: number): typeof coverageByCode[number] {
  if ((facts & CoverageFact.dispatched) === 0) return 'not-applicable'
  if ((facts & CoverageFact.allComplete) !== 0) return 'complete'
  if ((facts & CoverageFact.reported) !== 0) return 'partial'
  return (facts & CoverageFact.estimated) !== 0 ? 'estimated' : 'missing'
}
