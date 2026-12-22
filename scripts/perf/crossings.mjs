#!/usr/bin/env node
// Linux with the Node executable's napi:* uprobes registered. See wire-probe.md.
// node scripts/perf/crossings.mjs [--prior ARCHIVE] [--out counts.json] [--detail entries.json] [--ceilings limits.json]
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, openSync, readFileSync, readSync, rmSync, writeFileSync, writeSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { nativePlatform } from '../rust-build/common.mts'
import { loadSdk } from './p1-agent-ab.mts'
import { fixture } from './offline-cases.mjs'

const workloads = ['tool-dispatch', 'tool-around', 'agent-wrapped', 'program-4', 'agent-3x4', 'team-3', 'team-12', 'reuse', 'embedMany']
const self = fileURLToPath(import.meta.url)
const root = fileURLToPath(new URL('../..', import.meta.url))
const samples = 3

// Count exported bindings, constructors, prototype calls and the installed
// flow entry points. Do not count arbitrary user callbacks as bindings.
function instrumentation() {
  let named = 0
  let imports = 0
  let entries = {}, byEntry = {}
  let active = '(outside named entries)'
  function track(label, run) {
    const outer = active
    active = label
    named++
    entries[label] = (entries[label] ?? 0) + 1
    try { return run() } finally { active = outer }
  }
  const seen = new Set()
  function observe(fn, key) {
    return new Proxy(fn, {
      construct(target, args, derived) {
        return track('new ' + key, () => Reflect.construct(target, args, derived))
      },
      apply(target, receiver, args) {
        const label = key === 'coreJsGlue'
          ? args[0] === 'runEffects' ? 'runEffects.' + args[1][0] : 'glue.' + args[0]
          : key
        const value = track(label, () => Reflect.apply(target, receiver, args))
        if (key === 'coreJsGlue') {
          if (['sessionFlow', 'managedFlow'].includes(args[0]) && typeof value === 'function') return observe(value, args[0] + '.invoke')
          if (args[0] === 'toolFlow' && value && typeof value === 'object') {
            for (const method of Object.keys(value)) {
              if (typeof value[method] === 'function') value[method] = observe(value[method], 'toolFlow.' + method)
            }
          }
        }
        return value
      },
    })
  }
  function wrap(binding) {
    const result = { ...binding }
    for (const [key, fn] of Object.entries(binding)) {
      if (typeof fn !== 'function') continue
      const proto = fn.prototype
      if (proto && !seen.has(proto)) {
        seen.add(proto)
        for (const [name, desc] of Object.entries(Object.getOwnPropertyDescriptors(proto))) {
          if (name !== 'constructor' && typeof desc.value === 'function' && (desc.configurable || desc.writable))
            Object.defineProperty(proto, name, { ...desc, value: observe(desc.value, key + '.' + name) })
        }
      }
      result[key] = observe(fn, key)
    }
    return result
  }
  function watchImports() {
    WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
      construct(target, args) {
        for (const mod of Object.values(args[1])) {
          for (const [key, fn] of Object.entries(mod)) {
            if (typeof fn === 'function') mod[key] = (...values) => {
              imports++
              byEntry[active] = (byEntry[active] ?? 0) + 1
              return fn(...values)
            }
          }
        }
        return Reflect.construct(target, args)
      },
    })
  }
  return { wrap, watchImports, reset() { imports = named = 0; entries = {}; byEntry = {} }, read: () => ({ named, imports, entries, byEntry }) }
}

// perf starts disabled. Wait for its acknowledgement at both boundaries.
function controller(dir) {
  const control = openSync(join(dir, 'control'), 'r+')
  const ack = openSync(join(dir, 'ack'), 'r+')
  const reply = Buffer.alloc(8)
  return command => {
    writeSync(control, command + '\n')
    const size = readSync(ack, reply)
    assert.equal(reply.toString('ascii', 0, size).replaceAll('\0', ''), 'ack\n')
  }
}

async function worker(backend, name, dir, prior) {
  globalThis.fetch = () => { throw new Error('offline fixture attempted fetch') }
  const count = instrumentation()
  if (backend === 'wasm') count.watchImports()
  let binding
  const sdk = await loadSdk(backend, raw => {
    binding = raw
    return count.wrap(raw)
  }, prior)
  const job = await fixture(name, sdk, prior ?? root)
  const gate = backend === 'native' ? controller(dir) : () => {}
  try {
    job.check(await job.measure())
    const rows = []
    const values = []
    gate('enable')
    for (let i = 0; i < samples; i++) {
      // Optional cache-pressure regression check. Only measure the workload.
      if (backend === 'wasm' && process.env.CROSSINGS_STRESS_NAMES === '1' && i === 1) {
        count.reset()
        for (let key = 0; key < 4096; key++) {
          const name = 'property' + key
          binding.coreJsGlue('terminalAccounting', ['optional', {}, { [name]: key }, name, value => value])
        }
      }
      count.reset()
      const value = await job.measure()
      rows.push(count.read())
      values.push(value)
    }
    gate('disable')
    for (const value of values) job.check(value)
    for (const row of rows) assert.deepEqual(row, rows[0], name)
    console.log(JSON.stringify(rows[0]))
  } finally {
    await job.close()
  }
}

// A partial uprobe installation silently undercounts. Check the actual
// imports of this carrier, including newly added Node-API primitives.
function requiredCounters(prior) {
  const addon = prior ? resolve(prior, 'sdk.node') : resolve(root, 'rust/npm', nativePlatform().suffix, 'sdk.node')
  const symbols = execFileSync('nm', ['-D', '--undefined-only', addon], { encoding: 'utf8' })
  const required = [...symbols.matchAll(/\bU napi_(\w+)/g)].map(match => 'napi:' + match[1])
  assert(required.length, 'No Node-API imports in ' + addon)
  return required
}

function probe(name, prior, required) {
  const dir = mkdtempSync(join(tmpdir(), 'sdk-crossings-'))
  try {
    const ctl = join(dir, 'control')
    const ack = join(dir, 'ack')
    const log = join(dir, 'stat')
    execFileSync('mkfifo', [ctl, ack])
    const run = backend => [process.execPath, '--max-semi-space-size=64', self, '--worker', backend, name, dir, ...(prior ? [prior] : [])]
    const native = JSON.parse(execFileSync('perf', ['stat', '-D', '-1', '--control', 'fifo:' + ctl + ',' + ack,
      '-x,', '-e', 'napi:*', '-o', log, '--', ...run('native')], { timeout: 60000 }))
    const counters = readFileSync(log, 'utf8').split('\n').map(line => line.split(','))
      .filter(row => row[2]?.startsWith('napi:') && row[2] !== 'napi:napi_poll')
    const found = new Set(counters.map(row => row[2]))
    for (const event of required) assert(found.has(event), 'Missing probe ' + event)
    const calls = counters.reduce((sum, [n]) => sum + Number(n), 0)
    assert(Number.isSafeInteger(calls) && calls > 0, 'Missing or incomplete Node-API probes')
    const [node, ...args] = run('wasm')
    const wasm = JSON.parse(execFileSync(node, args, { timeout: 60000 }))
    assert(wasm.imports > 0 && native.named > 0 && wasm.named > 0)
    return { detail: { native: native.entries, wasm: wasm.entries, imports: wasm.byEntry }, native: calls / samples, wasm: wasm.imports, named: { native: native.named, wasm: wasm.named } }
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}

function main() {
  const { values } = parseArgs({ options: { detail: { type: 'string' }, prior: { type: 'string' }, out: { type: 'string' }, ceilings: { type: 'string' } } })
  const prior = values.prior ?? process.env.PRIOR
  const required = requiredCounters(prior)
  const counts = {}
  const limits = {}
  const details = {}
  for (const name of workloads) {
    const { detail, ...row } = probe(name, prior && resolve(prior), required)
    details[name] = detail
    counts[name] = row
    limits[name] = { native: row.native * 2, wasm: row.wasm * 2 }
  }
  const json = data => JSON.stringify(data, null, 2) + '\n'
  if (values.detail) writeFileSync(values.detail, json(details))
  if (values.out) writeFileSync(values.out, json(counts))
  if (values.ceilings) writeFileSync(values.ceilings, json(limits))
  process.stdout.write(json(counts))
}

if (process.argv[2] === '--worker') await worker(...process.argv.slice(3))
else main()
