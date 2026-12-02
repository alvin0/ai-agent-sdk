import { invoke } from '../../fixture-runtime.ts'
import { toolsFor, fixture, grade } from './fixture.ts'
import { surface, allow, normalize } from './surface.ts'
import { createMemorySpillStore } from '@alvin0/ai-agent-sdk-core/agent'
import assert from 'node:assert/strict'

export function sessionOptions() {
  return {
    spillStore: createMemorySpillStore({ maxEntries: 128 }),
    interceptors: [{ name: 'host-read-only-policy', async before(call) { return call.toolName === 'update_row' ? { kind: 'deny', reason: 'Host policy forbids mutations' } : { kind: 'allow' } } }],
  }
}
export const grant = { experimentalPrograms: [{ tool: 'execute_program', allow, maxCalls: fixture.limits.programCallCap }] }

export async function replay(arm, code, mode) {
  const effects = { count: 0 }, calls = []
  const defs = toolsFor(calls, effects)
  const off = arm === 'OFF'
  const tool = off ? 'get_row' : 'execute_program'
  const r = await invoke(off ? defs : [...defs, surface(defs, arm, mode)], [{ tool, args: off ? { id: 'row-3' } : { code } }],
    { ...sessionOptions(), ...off ? {} : grant })
  const result = r.events.find(e => e.type === 'tool-result' && e.name === tool)?.output
  if (!result) throw Error('Scripted model produced no tool result: ' + JSON.stringify(r.codes))
  return { result, calls, effects: effects.count }
}

export async function verify() {
  const value = "await callTool('get_row',{id:'row-3'})"
  const typed = "await tools.get_row({id:'row-3'})"
  const cases = [
    ['OFF', '', 'strict', true], ['ON-JSON', 'return ' + value, 'strict', true],
    ['ON-JSON', value, 'strict', false], ['ON-TYPED', 'return ' + typed, 'normalize', true],
    ['ON-TYPED', 'async () => ' + typed, 'normalize', true],
    ['ON-TYPED', '```js\nconst row = ' + typed + ';\nrow\n```', 'normalize', true],
    ['ON-TYPED', value, 'normalize', true],
  ]
  const rows = []
  for (const [arm, code, mode, ok] of cases) {
    const { result, calls, effects } = await replay(arm, code, mode)
    const text = JSON.stringify(result)
    assert.equal(result.isError, false, text)
    if (!ok) assert.equal(result.value.result, null)
    if (ok) {
      assert.deepEqual(calls, ['get_row'])
      const payload = JSON.parse(result.content.find(c => c.type === 'text').text)
      assert.ok(grade(fixture.tasks.find(t => t.id === 'CONTROL-2'), JSON.stringify(payload.result ?? payload), effects).passed)
    }
    rows.push({ arm, code, mode, shape: normalize(code).shape, ok, valueReturned: result.value?.result !== null, error: result.error?.code ?? null, calls, effects })
  }
  return rows
}
