import { defineSkill, type RuntimeAgentDefinitionInput,
  type RuntimeAgentSessionOptions } from '@alvin0/ai-agent-sdk-core'
import type { ToolInterceptor } from '@alvin0/ai-agent-sdk-core/agent'
import { setTimeout as delay } from 'node:timers/promises'
import { analyst, listRows, listOwners, question, writer } from './fixture.ts'
import { program, type Step } from './script-model.ts'
import { log } from './record.ts'

export interface Case {
  id: string
  prompt: string
  agent?: Partial<RuntimeAgentDefinitionInput>
  session?: RuntimeAgentSessionOptions
  sync?: boolean
  step: Step
}
const once = (code: string): Step => round => round === 1 ? program(code) : 'done'
function countAnswer(sync = false): Step {
  return (round, _, __, messages) => {
    if (round === 1) return program(analyst(sync))
    const result = messages.at(-1)?.content.find(b => b.type === 'tool-result')
    const text = result?.content.find(b => b.type === 'text')
    if (!text || result?.isError) throw Error('Missing analyst result')
    return String(JSON.parse(text.text).result)
  }
}
const fix = 'return await tools.fix_rows({})'
const pair = [listRows, listOwners]
export function approval(allow: boolean, prefix = ''): Case {
  const id = prefix + (allow ? 'approval-grant' : 'approval-deny')
  const ask: ToolInterceptor = { name: 'ask-write', before: async (c, next) =>
    c.toolName === 'fix_rows' ? { kind: 'ask', reason: 'Confirm repair' } : next() }
  return { id, prompt: 'Fix all broken rows.', step: once(fix),
    agent: { tools: [writer(count => log(id, 'write', count))], experimentalCodeMode: { limits: { wallMs: 500 } } },
    session: { interceptors: [ask], approvals: { async request(req) {
      log(id, 'approval-start', req.toolName)
      if (allow) await delay(800)
      log(id, 'decision', allow)
      return allow ? 'allow' : 'deny'
    } } } }
}
export function safety(both: boolean, prefix = ''): Case {
  const id = prefix + (both ? 'safety-both' : 'safety-only')
  const policy: ToolInterceptor = { name: 'no-nested-writes', async before(c, next) {
    log(id, 'policy', { tool: c.toolName, parent: c.parentCallId ?? null })
    if (c.toolName === 'fix_rows' && c.parentCallId) return { kind: 'deny', reason: 'Repair requires a direct call' }
    return next()
  } }
  return { id, prompt: 'Fix all broken rows.', agent: { tools: [writer(count => log(id, 'write', count))],
    experimentalCodeMode: { exposure: both ? 'both' : 'code-only' } }, session: { interceptors: [policy] },
    step: (n, names, history) => {
      if (n === 1) return program(fix)
      if (n === 2 && history.includes('Repair requires a direct call') && names.includes('fix_rows')) {
        return { name: 'fix_rows', args: {} }
      }
      return 'done'
    } }
}
const bad = 'console.log("fetching"); return await tools.list_rows({page:0})'
export const recovery: Case = { id: 'recovery', prompt: 'Use code to read page 0. If unavailable, read page 1.',
  step: (n, _, h) => {
    if (n === 1) return program(bad)
    if (n === 2 && ['fetching', 'toolsUsed', 'logs'].every(s => h.includes(s))) {
      return program('return (await tools.list_rows({page:1})).length')
    }
    return 'done'
  } }
const constrained = { allow: ['list_rows'], maxCalls: 2, exposure: 'code-only' as const, limits: { wallMs: 900 } }
const widen = (id: string, scope: RuntimeAgentSessionOptions['experimentalCodeMode'] & object): Case => ({
  id, prompt: 'List available tools.', agent: { experimentalCodeMode: constrained },
  session: { experimentalCodeMode: scope }, step: once('return TOOLS'),
})
export const cases: Case[] = [
  { id: 'analyst', prompt: question, step: countAnswer() },
  { id: 'sync', prompt: question, step: countAnswer(true), sync: true },
  approval(true), approval(false), safety(true), safety(false), recovery,
  { id: 'missing-return', prompt: 'Try an incomplete program.', step: once('const x = 1;') },
  { id: 'narrow', prompt: 'Check the effective grant.', agent: { tools: pair, experimentalCodeMode: { maxCalls: 5 } },
    session: { experimentalCodeMode: { allow: ['list_rows'], maxCalls: 1 } },
    step: once('await tools.list_rows({page:1}); return await tools.list_rows({page:2})') },
  { id: 'disabled', prompt: 'List owners.', session: { experimentalCodeMode: false },
    step: n => n === 1 ? { name: 'list_owners', args: {} } : 'done' },
  widen('widen-allow', { allow: ['list_owners'] }), widen('widen-calls', { maxCalls: 3 }),
  widen('widen-limit', { limits: { wallMs: 901 } }), widen('widen-exposure', { exposure: 'both' }),
  { id: 'skills', prompt: 'Load the audit skill.', agent: { skills: [
    defineSkill({ id: 'audit', description: 'Audit rows', instructions: 'Count the rows.' }),
  ] }, step: n => n === 1 ? { name: 'load_skill', args: { skillId: 'audit' } } : 'done' },
  { id: 'result-limit', prompt: 'Return a large value.',
    agent: { experimentalCodeMode: { limits: { maxResultBytes: 16 } } },
    step: once('return "x".repeat(17)') },
  { id: 'log-limit', prompt: 'Log over budget.', agent: { experimentalCodeMode: { limits: { maxLogBytes: 5 } } },
    step: once('console.log("abc"); console.log("éé"); console.log("XYZ"); return 9') },
]
