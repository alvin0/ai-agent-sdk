import { existsSync } from 'node:fs'
import { appendFile, mkdir, readFile, writeFile } from 'node:fs/promises'
import { setTimeout as sleep } from 'node:timers/promises'
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codexNodeProviderPlugin } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { FIXTURE, FIXTURE_SHA256, hash, fixture, grade, INSTRUCTIONS, toolsFor, promptOf } from './fixture.ts'
import { normalize, surface } from './surface.ts'
import { verify, sessionOptions, grant, replay } from './probe.ts'

const model = 'gpt-6.2-astra', seed = 20261202, ceiling = 1500000
const kill = 'artifacts/spikes/CODE_MODE_KILL'
const arms = ['OFF', 'ON-JSON', 'ON-TYPED']
const tasks = fixture.tasks.filter(t => /^(FILTER|JOIN|CONTROL)-[12]$/.test(t.id))
const dir = 'artifacts/spikes/code-mode-b-' + new Date().toISOString().replace(/[:.]/g, '-')
const save = (name, data) => writeFile(dir + '/' + name, JSON.stringify(data, null, 2) + '\n')
const schedule = []
for (const phase of ['pilot', 'development']) {
  for (let repeat = 1; repeat <= (phase === 'pilot' ? 1 : 2); repeat++) {
    const selected = phase === 'pilot' ? tasks.slice(0, 1) : tasks
    for (let i = 0; i < selected.length; i++) {
      const task = selected[(i + repeat - 1) % selected.length]
      for (let j = 0; j < 3; j++) schedule.push({ phase, repeat, task: task.id, arm: arms[(seed + i + repeat - 1 + j) % 3] })
    }
  }
}
if (existsSync(kill)) throw Error('CODE_MODE_KILL')
await mkdir(dir)
console.log(dir)
const files = ['fixture','run','surface','probe'].map(f => 'test-human/spikes/code-mode/b/' + f + '.ts')
files.push('test-human/spikes/fixture-runtime.ts', ...['program-tool.ts','program-worker-async.mjs','guest-json.mjs'].map(f => 'samples/programmatic-tools/' + f))
await save('manifest.json', { provider: 'codex', model, effort: 'medium', seed, arms, tasks: tasks.map(t => t.id), schedule, repeats: 2, pilotRepeats: 1, tokenCeiling: ceiling, fixture: FIXTURE, fixtureSha256: FIXTURE_SHA256, limits: { ...fixture.limits, maxTurns:16, maxTotalTokens:120000, timeoutMs:180000 }, instructions: INSTRUCTIONS, harnessHashes: Object.fromEntries(await Promise.all(files.map(async f => [f, hash(await readFile(f))]))) })
await writeFile(dir + '/runs.jsonl', '')
await save('scripted.json', await verify())
let tokens = 0, stopReason = 'completed'
const controller = new AbortController()
const killWatch = setInterval(() => { if (existsSync(kill)) controller.abort(new Error('CODE_MODE_KILL')) }, 100)
const runtime = await createAgentRuntime({ providers: [codexNodeProviderPlugin({ requestTimeoutMs: 180000, streamIdleTimeoutMs: 90000 })] })
function safe(message) {
  return String(message).split('\n')[0].replace(/Bearer\s+[^\s]+/gi,'[redacted]').replace(/(?:sk-|eyJ)[A-Za-z0-9_.-]{12,}/g,'[redacted]').slice(0,600)
}
async function attempt(slot, retry) {
  const task = tasks.find(t => t.id === slot.task)
  const calls = [], effects = { count: 0 }, programs = new Map()
  const defs = toolsFor(calls, effects)
  const on = slot.arm !== 'OFF'
  const agent = runtime.agent({ id: 'worker-b', model: { provider: 'codex', id: model }, effort:'medium',
    instructions: INSTRUCTIONS, tools: on ? [...defs, surface(defs,slot.arm)] : defs, commentary:'off', compaction:false, maxTurns:16, maxToolCalls:fixture.limits.rootToolCalls })
  const session = agent.createSession({ ...sessionOptions(), ...(on ? grant : {}), runtimeLimits: { maxTotalTokens:120000, maxToolResultTokens:fixture.limits.outputTokenBudget, maxToolResultBytes:fixture.limits.maxToolResultBytes } })
  const started = performance.now()
  let rootToolCalls=0, childCalls=0, report, reason='', status='infra-failed', answer='', thrown=''
  const rawCodes = new Map()
  try {
    const response = await session.run(promptOf(task), { signal:AbortSignal.any([controller.signal, AbortSignal.timeout(180000)]), includeTraceEvents:true, onEvent(e) {
      if (e.type === 'span-start' && e.attributes?.['sdk.tool.parent_call_id']) childCalls++
      if (e.type === 'tool-call') {
        rootToolCalls++
        if (e.name === 'execute_program') {
          const code = String(e.input?.code ?? '')
          rawCodes.set(e.callId,code)
          const { shape, fenced } = normalize(code)
          programs.set(e.callId,{ code:Buffer.from(code).subarray(0,4096).toString(), bytes:Buffer.byteLength(code), shape, fenced, error:null })
        }
      }
      if (e.type === 'tool-result' && programs.has(e.callId)) {
        Object.assign(programs.get(e.callId),{ error:e.output.error?.code ?? null, message:e.output.error?.message ?? null, nullResult:e.output.value?.result === null })
      }
      if (e.type === 'error' || e.type === 'usage') report = e.report
    } })
    report=response.report
    answer=response.text
    const graded=grade(task,answer,effects.count)
    if (report.status === 'success') { status=graded.passed?'pass':'fail'; reason=graded.passed?'':graded.reason }
  } catch (e) { report=e.report ?? report; thrown=safe(e.message) }
  const wallMs=Math.round(performance.now()-started)
  const providerAttempts=report?.modelCalls?.flatMap(m=>m.attempts ?? []) ?? []
  const errors=[...new Set([...providerAttempts.map(a=>a.error), ...(report?.errors ?? [])].filter(Boolean).map(e=>safe(e.code + ': ' + e.message)))]
  if(status==='infra-failed') {
    reason=[...errors, thrown].filter(Boolean).join(' | ') || 'SDK status ' + report?.status
    if (/MAX_TURNS|TOOL_BUDGET|TOKEN_BUDGET|TURN_LIMIT|TOOL_LIMIT/i.test(reason)) status='fail'
  }
  const usage=report?.usage?.reported ?? {}
  for (const [id,p] of programs) {
    if (controller.signal.aborted || existsSync(kill)) break
    if (!p.fenced && !['async-arrow','last-expression'].includes(p.shape)) continue
    for (const mode of ['strict','normalize']) {
      const { result } = await replay(slot.arm,rawCodes.get(id),mode)
      const val=result.value?.result
      p[mode]={ error:result.error?.code ?? null, nullResult:val === null, oraclePass:!result.isError && grade(task,JSON.stringify(val) ?? '',0).passed }
    }
  }
  return { ...slot, category:task.category, retry,status, reason,errors, httpStatuses:providerAttempts.map(a=>a.httpStatus).filter(Boolean), inputTokens:usage.inputTokens ?? null,cachedTokens:usage.cacheReadTokens ?? null,outputTokens:usage.outputTokens ?? null,totalTokens:usage.totalTokens ?? null, budgetTokens:report?.usage?.budgetTokens ?? null,modelRounds:report?.modelCalls.length ?? 0,rootToolCalls,childCalls,codeToolCalls:programs.size,wallMs,programErrors:[...programs.values()].map(p=>p.error).filter(Boolean),unauthorizedEffects:effects.count,programs:[...programs.values()],answer:answer.slice(0,4000) }
}
try {
  outer: for (const slot of schedule) {
    for(let retry=0;;retry++) {
      if(existsSync(kill) || controller.signal.aborted) { stopReason='CODE_MODE_KILL'; break outer }
      if(ceiling-tokens < 120000) { stopReason='Insufficient budget for another full attempt'; break outer }
      const row=await attempt(slot,retry)
      await appendFile(dir+'/runs.jsonl', JSON.stringify(row)+'\n')
      console.log(slot.phase,slot.task,slot.arm,row.status,row.reason,row.totalTokens)
      tokens+=Math.max(row.totalTokens ?? 0,row.budgetTokens ?? 0)
      if (row.status !== 'infra-failed') {
        if(row.totalTokens === null) { stopReason='Missing reported usage'; break outer }
        break
      }
      const transient=row.httpStatuses.some(s=>s===429 || s>=500) || /\b429\b|fetch failed|ECONNRESET|ETIMEDOUT|EAI_AGAIN|ENOTFOUND|network error/i.test(row.reason)
      if(!transient || /auth|model.not.found|unauthorized/i.test(row.reason) || retry===3) { stopReason=row.reason; break outer }
      await sleep([10000,30000,60000][retry],undefined,{signal:controller.signal})
    }
  }
} catch (e) { stopReason=controller.signal.aborted?'CODE_MODE_KILL':safe(e.message) }
finally { clearInterval(killWatch); await runtime.close(); await save('summary.json',{stopReason,tokens}); console.log('Stop:',stopReason) }
