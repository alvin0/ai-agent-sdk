import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "../../../packages/core/src/index.ts"
import { createManagedAgentTeam, defineAgent, defineTool } from "../../../packages/core/src/agent/index.ts"

type Options = Record<string, unknown>
type Script = readonly (readonly [tool: string, input: Options])[]

// Each worker calls its tool once and answers. The lead makes the calls of its
// script, one for each round, and answers.
class Model extends ModelAdapter {
  readonly #asked = new Set<string>()
  readonly read: string[] = []
  readonly script: Script
  #round = 0

  constructor(script: Script) {
    super()
    this.script = script
  }

  #next(worker: string | undefined) {
    if (worker === undefined) return this.script[this.#round++]
    if (this.#asked.has(worker)) return undefined
    this.#asked.add(worker)
    return ["check", {}] as const
  }

  override async *stream(options: { system?: string; messages: unknown }): AsyncGenerator<StreamChunk> {
    const worker = /You are managed worker '([^']+)'/.exec(options.system ?? "")?.[1]
    if (worker === undefined) this.read.push(JSON.stringify(options.messages))
    const call = this.#next(worker)
    if (call !== undefined) {
      const id = ToolCallId(`call-${worker ?? "lead"}-${this.#round}`)
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", id, name: call[0], arguments: JSON.stringify(call[1]),
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
      return
    }
    yield { type: "text-delta", index: 0, text: `${worker ?? "lead"} done` }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

export function openTeam(options: (worker: string) => Options, script: Script = [], team: Options = {}) {
  const registry = new ModelRegistry()
  const model = new Model(script)
  registry.registerAdapter(["offline"], model)
  const lead = defineAgent({
    id: "lead", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Lead.", compaction: false,
  })
  const parameters = { type: "object" }
  const check = defineTool({ name: "check", description: "Check.", parameters, execute: () => "ok" })
  return { model, team: createManagedAgentTeam({
    registry, lead, delegationMode: "explicit", maxWorkers: 2, collaboration: false,
    workerSessionOptionsFactory: ({ name }: { name: string }) => {
      const own = options(name)
      return own instanceof Promise ? own : { compaction: false, tools: [check], ...own }
    },
    ...team,
  } as never) }
}
