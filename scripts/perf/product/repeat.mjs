// node repeat.mjs COUNT native|wasm|subjects BASELINE WORKSPACE REPORT.json [runner arguments]
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { loadavg } from 'node:os'
import { fileURLToPath } from 'node:url'
import { setTimeout as delay } from 'node:timers/promises'
import { quiet } from './metrics.mjs'

function paired(row, values) {
  for (const [profile, { ratios }] of Object.entries(row.profiles)) {
    for (const key of ['cpu', 'throughput']) values.set([row.name, profile, key].join(' '), ratios[key].mean)
  }
  values.set(row.name + ' memory peakRss', row.memoryRatios.peakRss)
}

function subjects(rows, values) {
  for (const row of rows) {
    if (row.subject === '0.1.19') continue
    const base = rows.find(ref => ref.name === row.name && ref.subject === '0.1.19')
    const key = row.name + ' ' + row.subject + ' '
    for (const field of ['cpuMs', 'opsPerSecond', 'p50Ms', 'p95Ms']) {
      values.set(key + field, row.summary[field] / base.summary[field])
    }
    values.set(key + 'peakRss', row.peakKiB / base.peakKiB)
  }
}

function ratios(report) {
  assert(report.valid)
  const values = new Map()
  if (report.env.subjects) subjects(report.rows, values)
  else for (const row of report.rows) paired(row, values)
  return values
}

export function comparison(reports) {
  const runs = reports.map(ratios)
  const labels = [...runs[0].keys()]
  assert(labels.length)
  for (const run of runs) assert.deepEqual([...run.keys()], labels)
  return labels.map(label => {
    const values = runs.map(run => run.get(label))
    assert(values.every(Number.isFinite))
    const sorted = values.toSorted((a, b) => a - b)
    const mid = (values.length - 1) / 2
    const median = (sorted[Math.floor(mid)] + sorted[Math.ceil(mid)]) / 2
    return { label, values, median, min: sorted[0], max: sorted.at(-1) }
  })
}

export async function repeat(count, next) {
  const accepted = []
  for (let attempt = 1; accepted.length < count && attempt <= count * 3; attempt++) {
    const result = await next(attempt)
    if (result.status === 2 || (result.status === 0 && !result.report.valid)) continue
    if (result.status !== 0) return { status: result.status ?? 1 }
    accepted.push(result.report)
  }
  if (accepted.length !== count) return { status: 2 }
  const inputs = accepted.map(report => report.env.command)
  return { status: 0, inputs, comparisons: comparison(accepted) }
}

async function main([n, mode, baseline, candidate, filename, ...args]) {
  const count = Number(n)
  assert(Number.isSafeInteger(count) && count >= 2)
  assert(filename && ['subjects', 'native', 'wasm'].includes(mode))
  assert(!existsSync(filename), 'Choose a fresh report file')
  const runner = fileURLToPath(new URL('./run.mjs', import.meta.url))
  const base = filename.replace(/\.json$/, '') + '-' + Date.now()
  const result = await repeat(count, async attempt => {
    const raw = base + '-' + attempt + '.json'
    for (let wait = 0; loadavg()[0] > quiet.maxLoad1 && wait < 30; wait++) await delay(5000)
    const command = [runner, mode, baseline, candidate, raw, ...args]
    const child = spawnSync(process.execPath, command, { stdio: ['ignore', 'ignore', 'inherit'] })
    if (child.error) throw child.error
    if (child.status !== 0) return { status: child.status }
    const report = JSON.parse(readFileSync(raw, 'utf8'))
    report.env.command ??= [process.execPath, ...command]
    return { status: child.status, report }
  })
  if (result.status !== 0) {
    console.error('No comparison published. Runner exit', result.status)
    return result.status
  }
  const command = [process.execPath, ...process.argv.slice(1)]
  writeFileSync(filename, JSON.stringify({ command, ...result }, null, 2) + '\n')
  console.log('Ratios by valid run, then median')
  for (const { label, values, median } of result.comparisons) {
    console.log(label, ...values.map(value => value.toFixed(3)), 'median', median.toFixed(3))
  }
  return 0
}

if (import.meta.main) process.exitCode = await main(process.argv.slice(2))
