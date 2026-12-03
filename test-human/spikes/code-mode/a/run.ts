import { appendFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { resolve } from 'node:path'
import { cases, observations } from './conformance.ts'
import { fakeProbe, placement, shape, shapes, timing } from './probes.ts'

const kill = () => { if (existsSync('artifacts/spikes/CODE_MODE_KILL')) throw Error('CODE_MODE_KILL') }
kill()
const directory = resolve('artifacts/spikes/code-mode-a-'+new Date().toISOString().replace(/[:.]/g,'-'))
mkdirSync(directory)
const jobs = [
  ...['approval','input','slow'].flatMap(kind => (kind === 'slow' ? [true] : [false,true]).map(patched =>
    ({task:kind,category:'A1',arm:patched?'broker-aware':'sample',run:() => timing(kind,patched)}))),
  ...[false,true].map(large => ({task:large?'mcp-48':'ptc-4', category:'A2',arm:large?'section':'description',run:() => placement(large)})),
  ...cases.map(c => ({task:c.id,category:'A3',arm:'quickjs',run:c.run})),
  {task:'fake-bridge',category:'A3',arm:'fake',run:fakeProbe},
  ...shapes.map(([task],i) => ({task,category:'D4',arm:'normalize',run:() => shape(i)})),
]
const scripts = 'test-human/spikes/code-mode/a'
const files = [...readdirSync(scripts).filter(s=>s.endsWith('.ts')).map(s => scripts+'/'+s),
  ...['program-tool.ts','program-worker-async.mjs','guest-json.mjs'].map(s => 'samples/programmatic-tools/'+s),
  'test-human/spikes/ptc-conformance.ts','test-human/spikes/ptc-benchmark.ts',
  'artifacts/spikes/ptc-preparation-2026-09-26T04-51-14-586Z/fixtures.json']
const hashes = Object.fromEntries(files.map(f => [f,createHash('sha256').update(readFileSync(f)).digest('hex')]))
const save = (file,obj) => writeFileSync(resolve(directory,file),JSON.stringify(obj,null,2)+'\n')
save('manifest.json',{model:'fixture/scripted',effort:null,phase:'offline',seed:0,order:'listed',repeats:1,
  node:process.version,arms:[...new Set(jobs.map(j=>j.arm))],tasks:jobs.map(({run,...j})=>j),sha256:hashes})
console.log(directory)
const summary = []
for (const job of jobs) {
  kill()
  observations.length = 0
  let detail
  let reason = null
  try { detail = await job.run(); if (detail?.passed === false) reason = 'conformance oracle failed' }
  catch (e) { reason = String(e) }
  const status = reason ? 'fail':'pass'
  for (const [i,r] of observations.entries()) {
    const root = r.events.filter(e => e.type === 'tool-call')
    const children = r.events.filter(e => e.type === 'span-start' && e.attributes?.['sdk.tool.parent_call_id'])
    const codes = r.programResults.flatMap(o => [...new Set(JSON.stringify(o).match(/\b(?:PROGRAM|EXECUTOR|TOOL|STRUCTURED_OUTPUT)_[A-Z_]+\b/g) ?? [])])
    const row = {task:job.task,category:job.category,arm:job.arm,repeat:1,phase:'offline',session:i+1,status,
      reason, runtimeFailure:r.failure ?? null, inputTokens:r.usage?.inputTokens ?? null,cachedInputTokens:r.usage?.cachedInputTokens ?? null,
      outputTokens:r.usage?.outputTokens ?? null,totalTokens:r.usage?.totalTokens ?? null,modelRounds:r.requests.length,
      rootToolCalls:root.length, childCalls:children.length, codeToolCalls:root.filter(e=>e.name==='execute_program').length,
      wallMs:r.elapsedMs,programErrorCodes:codes,unauthorizedEffects:r.counts.write,code:r.scripts.join('\n').slice(0,4096),
      programResults:r.programResults,counts:r.counts}
    appendFileSync(resolve(directory,'runs.jsonl'),JSON.stringify(row)+'\n')
  }
  summary.push({task:job.task,category:job.category,arm:job.arm,status,reason,detail})
  console.log(job.task,job.arm,status,reason ?? '')
}
save('results.json',summary)
if (summary.some(r => r.status !== 'pass')) process.exitCode=1

