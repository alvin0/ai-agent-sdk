import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { runtimePackages } from './common.mts'

type Counts = Record<string, number>

export function requireDispatch(backend: string, counts: Counts) {
  for (const { slug } of runtimePackages) {
    if ((counts[slug] ?? 0) === 0) throw new Error(`The suite did not exercise the ${slug} ${backend} ABI.`)
  }
}

function name(backend: string, index: number) {
  return `dispatch-${backend}-${index}.json`
}

/** Only aggregate ABI counters leave the worker. */
export function saveDispatch(backend: string, shard: string, totals: Counts) {
  const [index] = shard.split('/').map(Number)
  const calls = Object.fromEntries(runtimePackages.map(({ slug }) => [slug, totals[slug] ?? 0]))
  writeFileSync(name(backend, index!), JSON.stringify({ backend, shard, calls }))
}

export function verifyDispatch(dir: string, backend: string, count: number) {
  const totals: Counts = {}
  for (let i = 1; i <= count; i++) {
    const report = JSON.parse(readFileSync(join(dir, name(backend, i)), 'utf8'))
    if (report.backend !== backend || report.shard !== `${i}/${count}`) throw new Error('Mismatched suite shard')
    for (const { slug } of runtimePackages) {
      const calls = report.calls[slug]
      if (!Number.isSafeInteger(calls) || calls < 0) throw new Error(`Invalid dispatch count for ${slug}`)
      totals[slug] = (totals[slug] ?? 0) + calls
    }
  }
  requireDispatch(backend, totals)
}
