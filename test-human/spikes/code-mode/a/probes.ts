import assert from 'node:assert/strict'
import { setTimeout as delay } from 'node:timers/promises'
import { defineTool, estimateTextTokens } from '@alvin0/ai-agent-sdk-core/agent'
import { serializeResponsesRequest, openAiResponsesProtocol } from '@alvin0/ai-agent-sdk-protocol-responses'
import { createProgramTool } from '../../../../samples/programmatic-tools/program-tool.ts'
import { harness } from './conformance.ts'
import { quickjs } from './quickjs.ts'
import { adaptedTool } from './tool.ts'
import { HumanWait } from './wall.ts'
import { toolsFor } from './fixture.ts'
import { renderCodeModeTypes, syntheticCatalog } from './types.ts'
import { guestProbe } from './normalize.ts'
import { fake, fakeCode } from './fake.test.ts'

export const shapes = [
  ['body', 'const n = 6; return n * 7', 42],
  ['arrow', 'async () => (await callTool("read_rows",{page:42})).total', 42],
  ['statements', 'const n = 6; const factor = 7; n * factor;', 42],
  ['asi', 'const n = 6\nn * 7', 42],
  ['fence', '```js\nconst n = 6; n * 7\n```', 42],
  ['object-or-label', '{answer:42}', {answer:42}],
  ['return-newline', 'return\n42', null],
  ['syntax', 'const x = ;', 'ERROR'],
  ['continued-expression', 'const n = 6; n\n * 7', 42],
  ['initializer-continuation','const n = 40\n+ 2',null],
  ['declaration-only','const x = 42',null],
] as const

const output = run => run.programResults[0]

export async function shape(index: number) {
  const [name, source, expected] = shapes[index]
  const run = await harness({code:guestProbe(source)})
  const out = output(run)
  if (expected === 'ERROR') assert.equal(out?.isError, true)
  else assert.deepEqual(out?.value?.result, expected)
  return {name, source, output:out}
}
export async function fakeProbe() {
  const run = await harness({code:fakeCode, factory:opts => adaptedTool(opts, fake)})
  assert.equal(output(run)?.value?.result,'row-6')
  return {output:output(run), counts:run.counts}
}

export async function timing(kind: 'approval'|'input'|'slow', patched: boolean) {
  const wait = new HumanWait()
  const waits: any[] = []
  async function person(request, signal, decision) {
    const entry = {callId: request.callId, elapsedMs:0, settled:'pending'}
    waits.push(entry)
    const start = performance.now()
    return wait.during(async () => {
      try { await delay(3000, null, {signal}); entry.settled='answered'; return decision }
      catch (e) { if (!signal?.aborted) throw e; entry.settled='cancelled'; return 'abort' }
      finally { entry.elapsedMs = Math.round(performance.now()-start) }
    })
  }
  const input = kind === 'input'
  const name = input ? 'request_user_input' : 'read_rows'
  const args = input ? {questions:[{id:'pick',header:'Pick',question:'Choose a value.',options:[
    {label:'One',description:'First value'},{label:'Two',description:'Second value'}]}]} : {page:1}
  const run = await harness({
    code:'/*native*/return await callTool('+JSON.stringify(name)+','+JSON.stringify(args)+')',
    granted:[name], limits:{wallMs:1500},
    factory:patched ? opts => adaptedTool(opts, quickjs({...opts,wait})) : createProgramTool,
    ...(kind === 'approval' ? {
      interceptors:[{name:'ask-child',before:async c => c.toolName === name ? {kind:'ask'} : {kind:'allow'}}],
      approvals:{request:(r,s) => person(r,s,'allow')},
    } : {}),
    ...(input ? {mode:'deep-human-in-loop',sessionOptions:{userInput:{request:(r,s) => person(r,s,{answers:{pick:{answers:['One']}}})}}} : {}),
    ...(kind === 'slow' ? {readDelayMs:1800} : {}),
  })
  const out = output(run)
  if (kind !== 'slow') assert.equal(waits.length,1)
  if (!patched || kind === 'slow') assert.equal(out?.error?.code,'PROGRAM_DEADLINE')
  else if (input) assert.deepEqual(out?.value?.result,{answers:{pick:{answers:['One']}}})
  else assert.equal(out?.value?.result?.id,'row-1')
  return {waits, output:out, readBodies:run.counts.read}
}

export async function placement(large: boolean) {
  const defs = large ? syntheticCatalog().map(d => defineTool({...d, execute:() => ({})})) : toolsFor([], {count:0}).slice(0,4)
  const names = defs.map(d => d.name)
  const descriptors = defs.map(d => ({name:d.name, description:d.description,parameters:d.parameters,
    output:d.experimentalOutputSchema ? 'declared' as const : 'unknown' as const, outputSchema:d.experimentalOutputSchema}))
  const block = renderCodeModeTypes(descriptors)
  const surface = large ? 'section' : 'description'
  const inputs: unknown[] = []
  const run = await harness({
    granted:names, catalog:defs,
    factory:opts => {
      const tool = adaptedTool(opts)
      return large ? tool : defineTool({...tool,description:tool.description+'\n'+block})
    },
    sessionOptions:large ? {contextSections:[{id:'code-types',resolve(input) {
      inputs.push(Object.keys(input))
      return {revision:'snapshot',text:block}
    }}]} : {},
    code:large ? '/*native*/return TOOLS.map(t=>t.name)' : '/*native*/return TOOLS',
  })
  const first = run.requests[0]
  const wire = serializeResponsesRequest({options:first},openAiResponsesProtocol.defaultDialect)
  const wireTools = wire.tools.filter(t => names.includes(t.name))
  assert.equal(wireTools.length,names.length)
  assert.equal(run.requests.length,2)
  const hasBlock = request => large
    ? request.messages.some(m => m.content.some(b => b.type === 'text' && b.text.includes(block)))
    : request.tools.some(t => t.name === 'execute_program' && t.description.endsWith(block))
  assert.ok(run.requests.every(hasBlock))
  if (large) {
    assert.deepEqual(output(run)?.value?.result,names)
    assert.match(block, /"search-issue"\(input:/)
    assert.ok(block.includes('updated?: { since?: string; until?: string }') && block.includes('labels?: Array<string>'))
    assert.ok(block.includes('"open" | "closed" | "all"'))
  } else assert.equal(renderCodeModeTypes(output(run)?.value?.result),block)
  const size = s => ({chars:s.length,charsOver4:s.length/4,sdkTokens:estimateTextTokens(s)})
  return {surface, resolvedInputs:inputs, requestsWithBlock:run.requests.map(hasBlock), count:names.length,
    block,wireTools,typeSize:size(block),wireSize:size(JSON.stringify(wireTools))}
}
