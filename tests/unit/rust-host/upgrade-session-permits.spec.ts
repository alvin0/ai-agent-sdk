import { expect, it } from "vitest"
import { ModelRegistry, defineAgent } from "@alvin0/ai-agent-sdk-core"
import { Script } from "./upgrade-fixture"

function fixture() {
  const registry = new ModelRegistry()
  const model = new Script([])
  registry.registerAdapter(["p"], model)
  const agent = defineAgent({ id: "permits", instructions: "Test", provider: "p", model: "gpt-6-luna",
    compaction: false })
  return { session: agent.createSession({ registry }), model }
}

function sequence(seed: number) {
  const methods = ["run", "stream", "compact", "inject", "reset", "overlap", "close"]
  const calls = ["run", "run", "stream", "stream"]
  let state = seed
  for (let index = 0; index < 15; index++) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0
    const method = methods[state % (index < 10 ? methods.length - 1 : methods.length)]!
    calls.push(method, method)
  }
  return [...calls, "close", "run", "stream", "reset", "inject", "close"]
}

type Session = ReturnType<typeof fixture>["session"]
type Options = { signal?: AbortSignal }

async function invoke(session: Session, name: string, options: Options) {
  switch (name) {
    case "run": return (await session.run("text", options)).text
    case "stream": {
      const handle = session.stream("text", options)
      const events: string[] = []
      for await (const event of handle) events.push(event.type)
      return [events, (await handle.result).text]
    }
    case "compact": return (await session.compact(options)) !== null
    case "inject": return session.inject("extra")
    case "reset": return session.reset()
    case "close": return session.close()
    case "overlap": {
      const running = session.run("text", options)
      try { return await session.run("busy", options) }
      finally { await running }
    }
    default: throw new Error(name)
  }
}

async function exercise(calls: string[], options: Options) {
  const { session, model } = fixture()
  const results = []
  for (const method of calls) {
    try { results.push([method, "ok", await invoke(session, method, options)]) }
    catch (error) {
      const { name, code, message } = error as Error & { code?: string }
      results.push([method, "denied", name, code, message])
    }
    results.push([session.isRunning, model.requests.length])
  }
  return results
}

// A live signal is an own invocation option. It always requires fresh admission,
// while the empty invocation can reuse its previous idle grant.
it.each([17, 57, 1301, 20261229])("keeps admission stable across a sequence of leases (seed %i)", async seed => {
  const calls = sequence(seed)
  const fresh = await exercise(calls, { signal: new AbortController().signal })
  expect(await exercise(calls, {})).toEqual(fresh)
})
