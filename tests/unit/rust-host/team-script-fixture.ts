import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { createManagedAgentTeam, defineAgent, type AgentTeamEvent,
} from "../../../packages/core/src/agent/index.ts"

type Call = readonly [tool: string, input: object]
export interface Turn {
  readonly after?: () => Promise<unknown>
  readonly call?: Call
  readonly calls?: readonly Call[]
  readonly fail?: string
  readonly text?: string
  readonly end?: "max-tokens"
}
export type Script = Readonly<Record<string, readonly (Call | Turn | undefined)[]>>

export function gate() {
  let open = () => {}
  const passed = new Promise<void>(resolve => { open = resolve })
  return { passed: () => passed, open: () => { open() } }
}

// A long text is shown by its kind. The names and the results of the workers are what matters.
function brief(text: string) {
  const reports = [...text.matchAll(/"worker":"(\w+)","status":"(\w+)","text":"([^"]*)"/g)]
  if (text.startsWith("Managed worker settlement")) {
    return `notice(${reports.map(([, worker, status, answer]) => [worker, status, answer].join(" ")).join(", ")})`
  }
  return text.replace(/^<task-memory>[^]*/, "").replace(/^A2A message \S+ from (\w+):$/, "from $1:")
}

function added(messages: GenerateOptions["messages"]) {
  const last = messages.findLastIndex(message => message.role === "assistant")
  return messages.slice(last + 1).flatMap(message => typeof message.content === "string" ? [message.content]
    : message.content.flatMap(block => {
      if (block.type === "text") return [block.text]
      if (block.type !== "tool-result") return []
      return ["= " + block.content.map(part => part.type === "text" ? part.text : "").join("")]
    }))
}

// Each member follows its script and then answers. `log` has one line for each request of a model,
// with the input that is new in it. `inputs` has the full texts.
export class ScriptModel extends ModelAdapter {
  readonly log: string[] = []
  readonly inputs: string[] = []
  readonly requests: GenerateOptions[] = []
  readonly #counts = new Map<string, number>()
  readonly script: Script

  constructor(script: Script) {
    super()
    this.script = script
  }

  #select(request: GenerateOptions) {
    this.requests.push(request)
    const { messages, system = "" } = request
    const text = system + JSON.stringify(messages)
    const name = system.includes("Lead.") ? "lead" : /managed worker '(\w+)'|agent-team member '(\w+)'/.exec(text)
      ?.slice(1).find(value => value !== undefined) ?? "?"
    const count = (this.#counts.get(name) ?? 0) + 1
    this.#counts.set(name, count)
    const input = added(messages)
    this.inputs.push(...input)
    this.log.push(`${name} ${count}: ${input.map(brief).filter(line => line !== "").join(" | ")}`)
    const step = this.script[name]?.[count - 1]
    const turn: Turn = Array.isArray(step) ? { call: step as unknown as Call } : step as Turn | undefined ?? {}
    return { name, count, turn }
  }

  override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
    const { name, count, turn } = this.#select(request)
    const { signal } = request
    if (turn.after !== undefined) await Promise.race([turn.after(), new Promise<never>((_, reject) => {
      signal?.addEventListener("abort", () => { reject(signal.reason as Error) })
    })])
    if (turn.fail !== undefined) throw new Error(turn.fail)
    const calls = turn.calls ?? (turn.call === undefined ? [] : [turn.call])
    for (const [index, [tool, args]] of calls.entries()) {
      yield { type: "block-end", index, block: { type: "tool-call", name: tool, arguments: JSON.stringify(args),
        id: ToolCallId(`${name}-${count}` + (index === 0 ? "" : `-${index}`)) } }
    }
    if (calls.length > 0) {
      yield { type: "finish", reason: { kind: "tool-calls" } }
      return
    }
    yield { type: "text-delta", index: 0, text: turn.text ?? `${name} ${count}` }
    yield { type: "finish", reason: { kind: turn.end ?? "stop" } }
  }
}

/** The timeline of a team: one line for each event of these kinds. */
export function told(events: readonly AgentTeamEvent[], ...kinds: readonly string[]) {
  return events.flatMap(event => {
    if (event.type !== "team-timeline" || !kinds.includes(event.kind)) return []
    const { kind, member, activation, workers, code, busy } = event as unknown as Readonly<Record<string, unknown>>
    const cause = activation as { source: string; sender?: string } | undefined
    return [[kind, member, cause?.source, cause?.sender, workers, code,
      busy === undefined ? "" : `busy=${busy as number}`]
      .filter(Boolean).join(" ")]
  })
}

export function openScript(script: Script, options: object = {}) {
  const registry = new ModelRegistry()
  const model = new ScriptModel(script)
  registry.registerAdapter(["offline"], model)
  const define = (id: string, instructions: string) => defineAgent({
    id, provider: "offline", model: "gpt-6-luna", mode: "basic", instructions, compaction: false,
  })
  const events: AgentTeamEvent[] = []
  const team = createManagedAgentTeam({
    registry, lead: define("lead", "Lead."), workerTemplate: define("worker", "Work."), delegationMode: "proactive",
    progressiveToolDisclosure: false, team: { onEvent: event => { events.push(event) } }, ...options,
  })
  return { team, log: model.log, inputs: model.inputs, requests: model.requests, events }
}
