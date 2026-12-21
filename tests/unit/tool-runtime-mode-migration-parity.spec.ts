import { expect, it, vi } from 'vitest'
import { buildAgentTurnOptions, type AgentTurnSetup } from '../../packages/core/src/agent/mode/run-agent-setup.ts'
import { CombinedToolCatalog } from '../../packages/core/src/agent/mode/support/control-catalog.ts'
import type { ToolDefinition } from '../../packages/core/src/agent/tool/definition.ts'
import { createModelEvidenceReducer, diagnosticLineNumbers, reduceEvidence, type EvidenceReductionInput }
  from '../../packages/core/src/agent/tool/evidence-reducer.ts'
import { validateJsonFileContent } from '../../packages/core/src/agent/tool/json-write-guard.ts'
import { ProgramWaits } from '../../packages/core/src/agent/tool/program-waits.ts'
import { projectCallInput } from '../../packages/core/src/runtime/model-input-policy.ts'
import { validateAdapterInfo, validateRuntimeDefaults } from '../../packages/core/src/runtime/registry-support.ts'
import type { ProviderInfo, RuntimeDefaults } from '../../packages/core/src/contract/model-info.ts'
import setups from '../fixtures/parity/deep-mode/turn-setup.json'
import catalog from '../fixtures/parity/deep-mode/control-catalog.json'
import modelInput from '../fixtures/parity/runtime/model-input.json'
import registry from '../fixtures/parity/runtime/registry-support.json'
import evidence from '../fixtures/parity/tool/evidence-reduction.json'
import jsonWrites from '../fixtures/parity/tool/json-write-guard.json'
import program from '../fixtures/parity/tool/program-waits.json'

it('replays the seeded program waits and active deadlines', () => {
  const order: unknown[][] = []
  let now = 0
  let next = 0
  const pending = new Map<number, { at: number; callback: () => void }>()
  vi.stubGlobal('performance', { now: () => now })
  vi.stubGlobal('setTimeout', (callback: () => void, delay: number) => {
    const id = ++next
    pending.set(id, { at: now + delay, callback })
    order.push(['arm', delay])
    return id
  })
  vi.stubGlobal('clearTimeout', (id: number) => { if (pending.delete(id)) order.push(['cancel']) })
  try {
    const waits = new ProgramWaits()
    const release = new Map<string, () => void>()
    for (const [operation, identifier, value] of program.steps) {
      const name = String(identifier)
      switch (operation) {
        case 'activity':
          release.set(name, ProgramWaits.trackActivity((...args) => order.push([name, ...args]), Boolean(value), waits))
          break
        case 'timer': release.set(name, waits.timer(Number(value), () => order.push(['expire', name]))); break
        case 'start': release.set(name, waits.start()); break
        case 'subscribe': release.set(name, waits.subscribe(waiting => order.push([name, waiting]))); break
        case 'release': release.get(name)!(); break
        case 'advance':
          now += Number(identifier)
          for (const [id, { at, callback }] of pending) if (at <= now) { pending.delete(id); callback() }
          break
      }
    }
  } finally { vi.unstubAllGlobals() }
  expect(order).toEqual(program.order)
})

function tool(name: string): ToolDefinition {
  return { name, description: name, parameters: {}, execute: () => null, isConcurrencySafe: () => name === 'task' }
}

it.each(catalog.rows)('replays the live control catalog for $initial with $additions', row => {
  let names = row.initial
  const base = {
    get: (name: string) => names.includes(name) ? tool(name) : undefined,
    has: (name: string) => names.includes(name), names: () => names,
    schemas: () => names.map(name => ({ name, description: name, parameters: {} })),
    executionMode: () => 'exclusive' as const,
  }
  const compose = () => new CombinedToolCatalog(base, row.additions.map(tool))
  if ('error' in row) {
    expect(compose).toThrow(row.error)
  } else {
    const combined = compose()
    names = row.late
    expect({ names: combined.names(), schemas: combined.schemas().map(schema => schema.name) }).toEqual(row.result)
  }
})

function capture(callback: () => unknown) {
  try { return { value: callback() ?? null } }
  catch (error) {
    const { name, message, code } = error as Error & { code?: string }
    return code === undefined ? { name, message } : { name, message, code }
  }
}

it.each(registry.defaults)('replays registry defaults $input', ({ input, outcome }) => {
  expect(capture(() => validateRuntimeDefaults(input as RuntimeDefaults))).toEqual(outcome)
})

it.each(registry.adapters)('replays adapter validation $input', ({ input, outcome }) => {
  expect(capture(() => validateAdapterInfo('api', input as ProviderInfo))).toEqual(outcome)
})

it.each(jsonWrites.rows)('replays the JSON write guard for $input.path', ({ input, outcome }) => {
  const result = capture(() => validateJsonFileContent(input.path, input.content, { validateJsonWrites: !input.disabled }))
  expect(result).toEqual(outcome ?? { value: null })
})

it.each(setups.rows)('replays the $input.mode turn setup', ({ input, output, finalize: tools }) => {
  const captured = buildAgentTurnOptions({
    ...input, deep: input.mode !== 'basic', broker: input.broker ? {} : undefined,
    signal: new AbortController().signal, options: { ...input.options, history: { entries: () => [1, 2, 3] } },
    state: {},
  } as unknown as AgentTurnSetup)
  const { finalize, history, signal, ...rest } = captured
  expect(JSON.parse(JSON.stringify(rest))).toEqual(output)
  expect(finalize?.tools).toEqual(tools)
  expect(history.entries()).toHaveLength(3)
  expect(signal?.aborted).toBe(false)
})

it.each(modelInput.rows)('replays model input admission and projection ($plan)', ({ input, model, outcome }) => {
  const result = capture(() => projectCallInput(
    input as unknown as Parameters<typeof projectCallInput>[0], model as unknown as Parameters<typeof projectCallInput>[1],
  ).messages)
  expect(result).toEqual(outcome)
})

it.each(evidence.rows)('replays diagnostic evidence ($input.status)', async row => {
  const input = { ...row.input, status: row.input.status as EvidenceReductionInput['status'],
    signal: new AbortController().signal }
  const candidate = { ...row.proposal, status: row.proposal.status as EvidenceReductionInput['status'] }
  expect(diagnosticLineNumbers(input.text)).toEqual(row.required)
  await expect(reduceEvidence(input, { reduce: async () => candidate })).resolves.toEqual(row.outcome)
  const reducer = createModelEvidenceReducer({
    async generate({ system, prompt, signal }) {
      expect({ system, prompt }).toEqual(row.request)
      expect(signal).toBe(input.signal)
      return JSON.stringify(candidate)
    },
  })
  await expect(reducer.reduce(input)).resolves.toEqual(candidate)
})
