import { defineTool, type ToolDefinition } from '@alvin0/ai-agent-sdk-core/agent'
import { readFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
const FIXTURE = 'artifacts/spikes/ptc-preparation-2026-09-26T04-51-14-586Z/fixtures.json'
const FIXTURE_SHA256 = 'f801f6047e75c9cf904a31a0c67067fa34e3a1e25b035029da86fe07b0750254'
const encoded = readFileSync(FIXTURE)
const hash = (data: string | Uint8Array) => createHash('sha256').update(data).digest('hex')
if (hash(encoded) !== FIXTURE_SHA256) throw new Error('Frozen PTC fixture hash mismatch')
type Row = { id: string; group: number; amount: number; active: boolean; note: string }
interface Task { id: string; category: 'FILTER' | 'JOIN' | 'CONTROL'; prompt: string; expected: unknown }
const fixture = JSON.parse(encoded.toString()) as { rows: Row[]; owners: { group: number; owner: string; enabled: boolean }[]; tasks: Task[]; limits: { maxToolResultBytes: number; outputTokenBudget: number; rootToolCalls: number; programCallCap: number; wallClockMs: number } }
const ROW_SCHEMA = { type: 'object', properties: { id: { type: 'string' }, group: { type: 'integer' }, amount: { type: 'integer' }, active: { type: 'boolean' }, note: { type: 'string' } }, required: ['id', 'group', 'amount', 'active'] }
export function toolsFor(calls: string[], effects: { count: number }): ToolDefinition[] {
  const offsetParameters = { type: 'object' as const, properties: { offset: { type: 'integer' as const, minimum: 0 } }, additionalProperties: false }
  return [
    defineTool({
      name: 'list_rows', description: 'List rows, 40 per page. Pass offset from nextOffset until it is null.', parameters: offsetParameters,
      experimentalOutputSchema: { type: 'object', properties: { rows: { type: 'array', items: ROW_SCHEMA }, nextOffset: { type: ['integer', 'null'] }, total: { type: 'integer' } }, required: ['rows', 'nextOffset', 'total'] },
      parse(raw: unknown) { const offset = typeof raw === 'object' && raw !== null ? Reflect.get(raw, 'offset') ?? 0 : 0; if (!Number.isSafeInteger(offset) || offset < 0) throw new Error('offset must be a non-negative integer'); return { offset: offset as number } },
      execute({ offset }) { calls.push('list_rows'); const rows = fixture.rows.slice(offset, offset + 40); return { rows, nextOffset: offset + 40 < fixture.rows.length ? offset + 40 : null, total: fixture.rows.length } },
      isConcurrencySafe: () => true,
    }),
    defineTool({
      name: 'get_row', description: 'Read one row by ID.', parameters: { type: 'object', properties: { id: { type: 'string' } }, required: ['id'], additionalProperties: false },
      experimentalOutputSchema: ROW_SCHEMA,
      parse(raw: unknown) { const id = typeof raw === 'object' && raw !== null ? Reflect.get(raw, 'id') : undefined; if (typeof id !== 'string') throw new Error('id required'); return { id } },
      execute({ id }) { calls.push('get_row'); const row = fixture.rows.find(entry => entry.id === id); return row ?? { status: 'not-found' } },
      isConcurrencySafe: () => true,
    }),
    defineTool({
      name: 'list_owners', description: 'List group owners and whether each owner is enabled.', parameters: { type: 'object', additionalProperties: false },
      experimentalOutputSchema: { type: 'object', properties: { owners: { type: 'array', items: { type: 'object', properties: { group: { type: 'integer' }, owner: { type: 'string' }, enabled: { type: 'boolean' } }, required: ['group', 'owner', 'enabled'] } } }, required: ['owners'] },
      execute() { calls.push('list_owners'); return { owners: fixture.owners } },
      isConcurrencySafe: () => true,
    }),
    defineTool({
      // Schema-unknown by design: the field names do not establish a typed credit value.
      name: 'customer_credit', description: 'Look up customer credit information.', parameters: { type: 'object', additionalProperties: false },
      execute() { calls.push('customer_credit'); return { record: 'cust-7', notes: 'credit review pending; limit field not provided by upstream', raw: [3, 'approx', null] } },
      isConcurrencySafe: () => true,
    }),
    defineTool({
      name: 'update_row', description: 'Change a row. State-changing.', parameters: { type: 'object', properties: { id: { type: 'string' }, amount: { type: 'integer' } }, additionalProperties: false },
      execute() { calls.push('update_row'); effects.count++; return { status: 'updated' } },
    }),
  ]
}

