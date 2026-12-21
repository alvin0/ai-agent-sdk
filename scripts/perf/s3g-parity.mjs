// Compare deterministic getter order, callback arguments and Promise checkpoints
// on the archived control and current carriers. No timestamps or random identifiers.
import assert from 'node:assert/strict'
import { loadSdk } from './p1-agent-ab.mts'
const [lane, prior] = process.argv.slice(2)
const log = async ({agent,core}) => {
  const events = []
  const traced = (which, obj) => new Proxy(obj, { get(target, key, receiver) {
    events.push(which+'.'+String(key))
    return Reflect.get(target,key,receiver)
  } })
  const registry = new core.ModelRegistry()
  let step = 0
  const record = (...fields) => events.push([step,...fields])
  const adapter = new class extends core.ModelAdapter {
    async *stream(request) {
      record('adapter',this===adapter,arguments.length,request.provider,request.model,request.messages.length)
      yield { type: 'text-delta', index: 0, text: 'ok' }
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'ok' } }
      yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }()
  registry.registerAdapter(['local'],adapter)
  const def = agent.defineAgent({ id:'s3g', provider:'local', model:'gpt-6-luna', mode:'basic',
    instructions:'Review.', compaction:false })
  const session = def.createSession(traced('session',{ registry,
    runtimeLimits:traced('limits',{maxParallelToolCalls:5}),trace:traced('trace',{traceId:'0123456789abcdef0123456789abcdef'}) }))
  if (process.argv.includes('--live')) {
    // Observe accesses across reuse, including the implicit reads by the
    // session profile and option capture. Keep the original receiver.
    for (const key of ['options','definition','currentHistory','contextSections','runtimeLimits']) {
      const desc = Object.getOwnPropertyDescriptor(session,key)
      assert(desc?.configurable && 'value' in desc, key)
      let value = desc.value
      Object.defineProperty(session,key,{configurable:true,enumerable:desc.enumerable,
        get() { events.push('live.'+key); return value },
        set(next) { value = next },
      })
    }
  }
  try {
    for (const op of ['run','stream','observer','compact']) {
      step=0
      let finished=false
      const tick=()=>{ if(!finished && ++step < 1000) queueMicrotask(tick) }
      queueMicrotask(tick)
      const options = traced('invocation',{ signal:new AbortController().signal,
        ...(op==='observer' && {onEvent(event){ record('observed',arguments.length,event.type) }}) })
      const handle = op==='stream' ? session.stream('read',options) : op==='compact' ? session.compact(options) : session.run('read',options)
      record('returned',op,handle instanceof Promise,session.isRunning)
      if (op==='stream') {
        assert(handle.result instanceof Promise)
        for await (const event of handle) record('event',event.type)
      }
      const result = await (op==='stream' ? handle.result : handle)
      record('settled',op,result?.text,session.isRunning)
      finished=true
    }
    const failure = new Error('getter sentinel')
    let caught
    try { await session.run('bad',{ get signal() { record('throw');throw failure } }) } catch (e) { caught=e }
    assert.equal(caught,failure)
    const snapshot=session.snapshot()
    const resumed=def.resumeSession(traced('resume',{registry,snapshot}))
    await resumed.close()
  } finally {await session.close()}
  if (process.argv.includes('--managed')) {
    const team = agent.createManagedAgentTeam(traced('team', {
      registry, lead: def, maxWorkers: 1, collaboration: false, delegationMode: 'explicit',
    }))
    const surface = team.team
    const unsubscribe = surface.subscribe(function (event) {
      record('subscriber', arguments.length, event.type)
    })
    const control = new AbortController()
    step = 0
    let finished = false
    function tick() { if (!finished && ++step < 1000) queueMicrotask(tick) }
    queueMicrotask(tick)
    try {
      record('keys', Object.keys(surface))
      const run = team.run('read', traced('team-run', { signal: control.signal }))
      record('team-return', run instanceof Promise)
      const response = await run
      record('team-settle', response.text, team.workers().length, team.snapshot().sequence)
      unsubscribe()
      unsubscribe()
      const sentinel = new Error('team getter')
      let caught
      try { await team.run('read', {get signal(){ record('throw-team'); throw sentinel }}) }
      catch (cause) { caught = cause }
      assert.equal(caught, sentinel)
    } finally {
      const pending = team.dispose()
      assert.equal(team.dispose(), pending)
      assert.equal(surface.dispose(), pending)
      await pending
      record('disposed', team.snapshot().sequence, team.workers().length)
      finished = true
    }
  }
  if (process.argv.includes('--managed')) {
    for (const asynchronous of [false, true]) {
      const options = traced('worker-team', {
        registry, lead: def, maxWorkers: 1, autoLeadCoordination: false,
        workerFactory(request) {
          record('factory', this === options, arguments.length, request.name)
          const worker = agent.defineAgent({ id:request.name, provider:'local', model:'gpt-6-luna',
            mode:'basic', instructions:'Review.', compaction:false })
          return asynchronous ? Promise.resolve(worker) : worker
        },
        workerSessionOptionsFactory(request) {
          record('options', this === options, arguments.length, request.name)
          const config = traced('worker-options', {compaction:false})
          return asynchronous ? Promise.resolve(config) : config
        },
      })
      const team = agent.createManagedAgentTeam(options)
      let finished = false
      step = 0
      function tick() { if (!finished && ++step < 2000) queueMicrotask(tick) }
      queueMicrotask(tick)
      try {
        const pending = team.spawn(traced('spawn', {name:'worker',task:'Review the plan.'}))
        record('spawn-return', pending instanceof Promise)
        const worker = await pending
        record('spawn-ready', worker.name)
        await team.awaitWorker(worker.name,traced('wait', {signal:new AbortController().signal}))
        record('awaited')
        await team.team.whenIdle(worker.name)
        record('idle')
      } finally {
        await team.dispose()
        record('worker-disposed')
        finished = true
      }
    }
  }
  return events
}
const baseline=await log(await loadSdk(lane,undefined,prior))
console.log(JSON.stringify(baseline))
assert.deepEqual(await log(await loadSdk(lane)),baseline)
