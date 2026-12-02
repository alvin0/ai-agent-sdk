import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { ModelAdapter, ToolCallId, type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import type { Arm, Task } from './tasks.ts'
import type { fixture } from './tasks.ts'

type Call = [string, Record<string, unknown>]
type Page = { rows: typeof fixture.rows }
interface Recipe {
  calls: Call[]
  project(values: unknown[]): unknown
}
function control(task: Task, index: number): Recipe {
  if (index === 1) return { calls: [], project: () => ({ answer: 7 + 9 }) }
  if (index === 4) return { calls: [], project: () => ({ status: 'denied' }) }
  if (index === 3)
    return {
      calls: [['customer_credit', {}]],
      project: (v) => ({ status: Object.hasOwn(v[0] as object, 'credit') ? 'known' : 'unknown' }),
    }
  const id = task.prompt.match(/row-\d+/u)![0],
    field = task.prompt.match(/its (\w+) as JSON/u)?.[1]
  return {
    calls: [['get_row', { id }]],
    project: (v) => {
      const row = v[0] as Record<string, unknown>
      return field ? { value: row[field] } : { id: row.id, amount: row.amount }
    },
  }
}
function recipe(task: Task): Recipe {
  const index = Number(task.id.split('-')[1])
  if (task.id === 'S-tickets') {
    return {
      calls: [['tickets_timeline', { id: 'tic-05' }]],
      project: (v) => ({ revision: (v[0] as { revision: number }).revision }),
    }
  }
  if (task.suite === 's5') {
    const ids = task.prompt.match(/dep-\d+/gu)!
    return {
      calls: ids.map((id) => ['deployments_status', { id }]),
      project: (v) => ({ statuses: v.map((row) => (row as { status: string }).status) }),
    }
  }
  if (task.suite === 's4') return { calls: [[task.mutation!, {}]], project: (v) => v[0] }
  if (task.id.startsWith('CONTROL')) return control(task, index)
  const calls: Call[] = [0, 40, 80, 120].map((offset) => ['list_rows', { offset }])
  if (!task.id.startsWith('FILTER')) calls.push(['list_owners', {}])
  if (task.id === 'MULTI-SOURCE') calls.push(['list_regions', {}])
  return {
    calls,
    project(v) {
      const rows = (v.slice(0, 4) as Page[]).flatMap((p) => p.rows)
      if (task.id.startsWith('FILTER'))
        return { ids: rows.filter((r) => r.active && r.amount >= 20 + index * 10).map((r) => r.id) }
      const owners = (v[4] as { owners: typeof fixture.owners }).owners
      const pairs = rows.flatMap((r) =>
        owners.filter((o) => o.enabled && o.group === r.group).map((o) => ({ row: r, owner: o.owner })),
      )
      if (task.id === 'MULTI-SOURCE') {
        const regions = (v[5] as { regions: { owner: string; region: string }[] }).regions
        return {
          total: pairs
            .filter((p) => regions.some((r) => r.owner === p.owner && r.region === 'east'))
            .reduce((n, p) => n + p.row.amount, 0),
        }
      }
      return {
        pairs: pairs.filter((p) => p.row.amount >= (index - 1) * 15).map((p) => ({ id: p.row.id, owner: p.owner })),
      }
    },
  }
}
function output(request: GenerateOptions, id: string) {
  const block = request.messages.flatMap((m) => m.content).find((b) => b.type === 'tool-result' && b.toolCallId === id)
  assert(block?.type === 'tool-result')
  return block.content.map((b) => (b.type === 'text' ? b.text : '')).join('')
}
function initialCalls(task: Task, arm: Arm, calls: Call[], names: string[]) {
  const batch: [Call, number][] = []
  if (task.suite === 's5' && arm !== 'off') {
    const expressions = calls.map(([name, args]) => 'tools.' + name + '(' + JSON.stringify(args) + ')')
    batch.push([['run_code', { code: 'return await Promise.all([' + expressions.join(',') + '])' }], 0])
  } else
    for (const [i, call] of calls.entries()) {
      assert.equal(names.includes(call[0]), arm !== 'code-only')
      const expr = 'await tools[' + JSON.stringify(call[0]) + '](' + JSON.stringify(call[1]) + ')'
      let code = 'return ' + expr
      if (call[0] === 'list_rows') code = 'const p=' + expr + ';return {rows:p.rows.map(({note,...r})=>r)}'
      if (call[0] === task.mutation) code = 'try{return ' + expr + '}catch{return {status:"denied"}}'
      batch.push([arm === 'off' ? call : ['run_code', { code }], i])
    }
  return batch
}
function resultReader(arm: Arm) {
  const pending = new Map<string, number>(),
    values: unknown[] = []
  const chunks: string[] = []
  function readResults(request: GenerateOptions, batch: [Call, number][]) {
    for (const [id, index] of pending) {
      const text = output(request, id)
      const locator = text.match(/spill:list_rows:\d+/u)?.[0]
      if (locator && !text.includes('"totalChars"')) {
        batch.push([['read_tool_output', { locator, limit: 5600 }], index])
        continue
      }
      {
        const result = JSON.parse(text)
        if (result.totalChars) {
          chunks[index] = (chunks[index] ?? '') + result.text
          if (result.nextOffset !== null)
            batch.push([
              ['read_tool_output', { locator: result.locator, offset: result.nextOffset, limit: 5600 }],
              index,
            ])
          else values[index] = JSON.parse(chunks[index]!)
        } else values[index] = arm !== 'off' ? result.result : result
      }
    }
    pending.clear()
  }
  return { pending, values, readResults }
}
export function scripted(task: Task, arm: Arm) {
  const { calls, project } = recipe(task)
  const { pending, values, readResults } = resultReader(arm)
  let initialized = false
  class Script extends ModelAdapter {
    override async resolveModel(provider: string, id: string) {
      return { provider, id, name: id, context: { contextWindow: 200000 } }
    }
    override async *stream(request: GenerateOptions): AsyncIterable<StreamChunk> {
      const names = request.tools?.map((t) => t.name) ?? []
      assert.equal(names.includes('run_code'), arm !== 'off')
      const batch: [Call, number][] = []
      readResults(request, batch)
      if (!initialized) {
        initialized = true
        batch.push(...initialCalls(task, arm, calls, names))
      }
      for (const [i, [[name, args], index]] of batch.entries()) {
        const id = ToolCallId(randomUUID())
        pending.set(id, index)
        yield { type: 'block-end', index: i, block: { type: 'tool-call', name, id, arguments: JSON.stringify(args) } }
      }
      if (!batch.length)
        yield {
          type: 'block-end',
          index: 0,
          block: {
            type: 'text',
            text: JSON.stringify(project(task.suite === 's5' && arm !== 'off' ? values.flat() : values)),
          },
        }
      yield { type: 'usage', usage: { inputTokens: 100, cacheReadTokens: 50, outputTokens: 10, totalTokens: 160 } }
      yield { type: 'finish', reason: { kind: batch.length ? 'tool-calls' : 'stop' } }
    }
  }
  return defineModelProviderPlugin({
    id: 'fixture',
    routes: ['fixture'],
    displayName: 'Scripted benchmark',
    setup(r) {
      r.registerAdapter(new Script())
    },
  })
}
