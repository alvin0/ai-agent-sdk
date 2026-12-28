import { readFileSync } from "node:fs"
import { createRequire, isBuiltin } from "node:module"
import { pathToFileURL } from "node:url"
import { createContext, SourceTextModule, SyntheticModule, type Module } from "node:vm"
import { Worker } from "node:worker_threads"

const sample = `
import { defineAgent, ModelRegistry, ModelAdapter } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
class Adapter extends ModelAdapter {
  async resolveModel(provider, id) { return { provider, id, name: id, context: { contextWindow: 32000 } } }
  async *stream(request) {
    const call = !request.messages.some(m => m.content.some(b => b.type === "tool-result"))
    if (!call) yield { type: "text-delta", index: 0, text: "ok" }
    const block = call ? { type: "tool-call", id: "c", name: "t", arguments: '{"value":[1]}' }
      : { type: "text", text: "ok" }
    yield { type: "block-end", index: 0, block }
    yield { type: "finish", reason: { kind: call ? "tool-calls" : "stop" } }
  }
}
const registry = new ModelRegistry()
registry.registerAdapter(["local"], new Adapter())
let own = false
const tool = defineTool({ name: "t", description: "t", parameters: { type: "object" },
  execute(args) { own = args instanceof Object && args.value instanceof Array; return "yes" } })
const def = { id: "a", provider: "local", model: "gpt-6-luna", instructions: "answer", tools: [tool] }
async function test() {
  let error
  try { defineAgent({ ...def, id: "" }) } catch (e) { error = e instanceof TypeError }
  const session = defineAgent(def).createSession({ registry })
  const pending = session.run("go")
  const response = await pending
  const chunks = []
  for await (const event of session.stream("again")) if (event.type === "text-delta") chunks.push(event.text)
  await session.close()
  const row = [error, pending instanceof Promise, response instanceof Object, response.text, own, chunks]
  console.log(JSON.stringify(row))
}
test().catch(e => { console.error(e); process.exitCode = 1 })
`

async function realm() {
  const context = createContext({ console, process, setTimeout, clearTimeout, setInterval, clearInterval,
    queueMicrotask, structuredClone, crypto, performance, URL, AbortController, AbortSignal, DOMException,
    TextDecoder, TextEncoder, atob, btoa, Buffer })
  const loaded = new Map<string, Module>()
  const main = new SourceTextModule(sample, { context, identifier: import.meta.url })
  await main.link((name, parent) => {
    const require = createRequire(parent.identifier)
    const file = require.resolve(name)
    const cached = loaded.get(file)
    if (cached) return cached
    const identifier = isBuiltin(file) ? file : pathToFileURL(file).href
    if (isBuiltin(file) || file.endsWith(".cjs")) {
      const value = require(file)
      const names = Object.keys(value).filter(key => key !== "default")
      const host = new SyntheticModule(["default", ...names], function () {
        this.setExport("default", value)
        for (const key of names) this.setExport(key, value[key])
      }, { context, identifier })
      loaded.set(file, host)
      return host
    }
    const source = new SourceTextModule(readFileSync(file, "utf8"), { context, identifier })
    loaded.set(file, source)
    return source
  })
  await main.evaluate()
}

async function commonjs() {
  const { rolldown } = await import("rolldown")
  const { execFileSync } = await import("node:child_process")
  const build = await rolldown({
    input: "runner.js", platform: "node",
    plugins: [{
      name: "commonjs-runner",
      resolveId(id) { return id === "runner.js" ? id : null },
      load(id) { return id === "runner.js" ? sample : null },
      transform(source, id) {
        if (id.includes("/dist-node/") && source.includes("import.meta")) throw new Error(id)
      },
    }],
  })
  try {
    const { output } = await build.generate({ format: "cjs" })
    const input = output[0].code
    process.stdout.write(execFileSync(process.execPath, ["--input-type=commonjs"], { input }))
  } finally { await build.close() }
}

if (process.argv[2] === "vm") await realm()
if (process.argv[2] === "cjs") await commonjs()
if (process.argv[2] === "worker" || process.argv[2] === "web") {
  const web = process.argv[2] === "web"
  const code = sample.replaceAll(/"(@alvin0[^"]+)"/g, (_, name) => {
    const file = import.meta.resolve(name)
    return JSON.stringify(web ? file.replace("/dist-node/", "/dist-web/") : file)
  })
  const worker = new Worker(new URL("data:text/javascript," + encodeURIComponent(code)),
    { resourceLimits: { maxOldGenerationSizeMb: web ? 128 : 64 } })
  worker.on("exit", code => { process.exitCode = code })
}
