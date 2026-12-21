// Run once per carrier and snapshot. PRIOR points to an archived dist and carrier pair.
import assert from 'node:assert/strict'
import { cases, loadSdk, stableOutput } from './p1-agent-ab.mts'

const [, , lane, selected, count = '6'] = process.argv
const plans = { ...cases }
for (const wrapped of [false,true]) plans[wrapped ? 'tool-around' : 'tool-dispatch'] = {
  iterations: 16,
  create({tools,core}) {
    const catalog = new tools.ToolRegistry()
    catalog.register(tools.defineTool({name:'read',description:'Read',parameters:{type:'object'},execute:args=>args.row}))
    let row = 0
    return {
      async measure() {
        const result = await tools.dispatchToolCall({
          catalog, call:{callId:core.ToolCallId('unique-'+row),toolName:'read',rawArguments:JSON.stringify({row:++row})},
          position:{turn:1,step:1},signal:new AbortController().signal,
          ...(wrapped && {interceptors:[{before:async()=>({kind:'allow'}),around:async(_,next)=>next()}]}),
        })
        assert.equal(result.value,row)
        return {ok:!result.isError}
      },
      check(output){assert.equal(output.ok,true)}
    }
  }
}
let entries = 0
let transitions = 0
const seen = new Set()
function instrument(binding) {
  const wrapped = { ...binding }
  for (const [name, fn] of Object.entries(binding)) {
    if (typeof fn !== 'function') continue
    const proto = fn.prototype
    if (proto && !seen.has(proto)) {
      seen.add(proto)
      for (const [key, desc] of Object.entries(Object.getOwnPropertyDescriptors(proto))) {
        if (!desc.configurable || key === 'constructor' || typeof desc.value !== 'function') continue
        Object.defineProperty(proto, key, { ...desc, value: new Proxy(desc.value, {
          apply(target, self, args) { entries++; return Reflect.apply(target, self, args) },
        }) })
      }
    }
    wrapped[name] = new Proxy(fn, {
      apply(target, self, args) {
        entries++
        if (name === 'coreJsGlue' && args[0] === 'toolFlow') {
          const methods = Reflect.apply(target, self, args)
          for (const key of Object.keys(methods)) {
            methods[key] = new Proxy(methods[key], {
              apply(entry, receiver, values) { transitions++; return Reflect.apply(entry, receiver, values) },
            })
          }
          return methods
        }
        return Reflect.apply(target, self, args)
      },
      construct(target, args, derived) { entries++; return Reflect.construct(target, args, derived) },
    })
  }
  return wrapped
}

// Direct dispatch can bypass the agent host entirely. Exercise the actual
// around and before continuations as a separate, explicitly labelled row.
plans['agent-wrapped'] = {
  create({ agent, core }) {
    const tally = { before: 0, around: 0 }
    const interceptors = [{
      name: 'pass',
      before(_, next) { tally.before++; return next() },
      around(_, next) { tally.around++; return next() },
    }]
    const job = cases['agent-3x4'].create({ core, agent: {
      ...agent,
      defineAgent(options) {
        const definition = agent.defineAgent(options)
        return { createSession: input => definition.createSession({ ...input, interceptors }) }
      },
    } })
    return {
      async measure() {
        tally.before = tally.around = 0
        const result = await job.measure()
        assert.deepEqual(tally, { before: 12, around: 12 })
        return result
      },
      check: job.check,
    }
  },
}

// With a workload and repetition count, use unwrapped bindings. For native,
// take the difference between napi-count totals at six and two repeats.
let imports = 0
if (selected && lane === 'wasm') {
  WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
    construct(target, args) {
      for (const mod of Object.values(args[1])) {
        for (const [key, fn] of Object.entries(mod)) {
          if (typeof fn === 'function') mod[key] = (...args) => { imports++; return fn(...args) }
        }
      }
      return Reflect.construct(target, args)
    },
  })
}
const sdk = await loadSdk(lane, selected ? undefined : instrument, process.env.PRIOR)
const names = selected ? [selected] : ['tool-dispatch','tool-around','agent-wrapped','program-4','agent-3x4','history-128','history-4096']
for (const name of names) {
  const job = plans[name].create(sdk)
  const project = value => stableOutput(name === 'agent-wrapped' ? 'agent-3x4' : name, value)
  const expected = project(await job.measure())
  const rows = []
  for (let n = 0; n < Number(count); n++) {
    entries = transitions = imports = 0
    const result = await job.measure()
    rows.push(selected ? imports : [entries, transitions])
    job.check(result)
    assert.deepEqual(project(result), expected)
  }
  console.log(lane, name, JSON.stringify(rows))
}
