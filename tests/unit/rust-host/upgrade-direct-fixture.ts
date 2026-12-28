import { createUserMessage, ModelAdapter, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { History, runAgent, runTurn, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { Script, tool, type Event } from "./upgrade-fixture"

export const entries = ["runTurn", "runAgent"] as const
export const question = { questions: [{ id: "q", header: "Pick", question: "Which?",
  options: ["A", "B"].map(label => ({ label, description: label + " option" })) }] }

export function direct(entry: typeof entries[number], replies: ConstructorParameters<typeof Script>[0] = [],
  slow = false) {
  const model = new Script(replies, slow)
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const history = new History()
  history.append({ kind: "user", message: createUserMessage({ source: { kind: "user" },
    content: [{ type: "text", text: "hi" }] }) })
  const tools = new ToolRegistry()
  tools.register(tool())
  const events: Event[] = []
  const run = async (extra: object = {}) => {
    const options = { registry, history, tools, config: { provider: "p", model: "test" }, ...extra }
    for await (const e of (entry === "runTurn" ? runTurn : runAgent)(options)) events.push(e as Event)
    return events.findLast(e => e.type === "turn-end")?.outcome
  }
  return { model, registry, history, tools, events, run,
    defaultResolver() {
      model.resolveModel = ModelAdapter.prototype.resolveModel.bind(model) as typeof model.resolveModel
    } }
}

export type Hook = { toolName?: string; reason?: unknown; error?: object; turn?: number; step?: number;
  durationMs?: number; result?: object; message?: string; notificationType?: string }
export function listen(names: string, handle: (name: string, input: Hook) => unknown) {
  return Object.fromEntries(names.split(" ").map(name => [name, [{ handler: (i: Hook) => handle(name, i) }]]))
}
