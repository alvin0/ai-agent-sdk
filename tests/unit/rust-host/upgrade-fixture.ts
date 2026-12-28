import { onTestFinished } from "vitest"
import { ModelAdapter, ModelRegistry, createAgentRuntime, defineAgent, defineMemoryStore,
  type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"

export const sleep = (ms: number) => new Promise<void>(resolve => setTimeout(resolve, ms))
export const call = (id = "a", name = "t", args = "{}") => ({ type: "tool-call", id, name, arguments: args })
export const say = (text: string, phase?: string) => ({ type: "text", text, ...(phase ? { phase } : {}) })
export const usage = { inputTokens: 5, outputTokens: 2 }
export function round(blocks: object[], kind = "stop", tokens: object = usage): StreamChunk[] {
  return [...blocks.map((block, index) => ({ type: "block-end", index, block })),
    { type: "usage", usage: tokens }, { type: "finish", reason: { kind } }] as StreamChunk[]
}
export const batch = (...calls: object[]) => round(calls.length ? calls : [call()], "tool-calls")
export const answer = (text = "ok"): StreamChunk[] => [
  { type: "block-start", index: 0, blockType: "text" }, { type: "text-delta", index: 0, text },
  ...round([say(text)]),
]
// Some adapters still supply retryable even though it is outside ModelFailure.
export function fail(retryable = false, code = "SERVER", message = "bad"): StreamChunk[] {
  const failure = { code, message, retryable }
  return [{ type: "finish", reason: { kind: "error", failure } }]
}

type Reply = StreamChunk[] | (() => StreamChunk[])
export class Script extends ModelAdapter {
  requests: GenerateOptions[] = []
  lookups: number[] = []
  resolves = 0
  onResolve?: () => void
  beforeChunk?: (chunk: StreamChunk) => void
  constructor(readonly replies: Reply[], readonly slow = false) { super() }
  override async resolveModel(provider: string, id: string) {
    this.resolves++
    this.onResolve?.()
    return { provider, id, name: id, inputModalities: ["text" as const], context: { contextWindow: 32000 } }
  }
  override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
    this.lookups.push(this.resolves)
    const reply = this.replies[this.requests.length] ?? answer()
    this.requests.push(request)
    const chunks = structuredClone(typeof reply === "function" ? reply() : reply)
    if (!this.slow) {
      yield* chunks
      return
    }
    for (const chunk of chunks) {
      await sleep(2)
      this.beforeChunk?.(chunk)
      yield chunk
    }
  }
}

export function tool(execute: (id: string) => number | Promise<number> = () => 1, name = "t", safe = false) {
  return defineTool({ name, description: name, parameters: { type: "object" },
    isConcurrencySafe: () => safe, execute: (_, ctx) => execute(ctx.callId) })
}

export function memory(failure = "", requirement = "required") {
  const store = defineMemoryStore({ id: "store",
    async load() {
      if (failure === "load") throw Error("load")
      return undefined
    },
    async commit() {
      if (failure === "commit") throw Error("commit")
      return { revision: "1" }
    },
  })
  return { store, requirement, bindingId: "b", scope: { kind: "conversation", namespace: "n" } }
}

export const skills = (list: () => Promise<never[]> = async () => { throw Error("list") }) => [
  { kind: "skill-provider", id: "source", list, async load() { throw Error("load") } },
]

export interface Observation {
  name: string
  phase: string
  correlation: { spanId: string; parentSpanId?: string }
  data?: { message?: string; hook?: string; operation?: string; status?: string; mode?: string; name?: string }
}

async function observed(model: Script, records: Observation[], def: object, options: object) {
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(model) } })
  const runtime = await createAgentRuntime({ providers: [plugin], observability: {
    mode: "operational", minimumLogLevel: "trace", exporters: [{
      boundary: "none", ownership: "owned", requirement: "best-effort",
      exporter: { kind: "observation-exporter", apiVersion: 1, id: "sink", supportedBoundaries: ["none"],
        async ready() {}, async shutdown() {},
        async export(batch) {
          records.push(...batch.events as unknown as Observation[])
          return { batchId: batch.id, acceptedEventIds: batch.events.map(e => e.eventId),
            acceptedRunIds: batch.runRecords.map(r => r.runId) }
        },
      },
    }],
  } })
  onTestFinished(async () => { await runtime.close() })
  return runtime.agent({ id: "a", instructions: "x", model: { provider: "p", id: "test" }, ...def })
    .createSession(options)
}

export interface Event {
  trace?: { traceId: string; spanId: string; parentSpanId?: string | null }
  text?: string
  attributes?: Record<string, unknown>
  output?: unknown
  type: string
  forcedFinal?: boolean
  dispatched?: boolean
  outcome?: { toolCalls: number }
  result?: { error?: { code: string; message: string } }
  error?: { code: string; message: string }
  usage?: object
}

interface Setup {
  replies?: Reply[]
  slow?: boolean
  def?: object
  session?: object
  runtime?: boolean
  control?: AbortController
  event?: (e: Event) => void
}

export async function fixture(o: Setup = {}) {
  const model = new Script(o.replies ?? [], o.slow)
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const records: Observation[] = [], events: Event[] = []
  const def = { tools: [tool()], maxTurns: 4, ...o.def }
  const session = o.runtime ? await observed(model, records, def, o.session ?? {})
    : defineAgent({ id: "a", instructions: "x", provider: "p", model: "test", ...def })
      .createSession({ registry, ...o.session })
  onTestFinished(async () => { await session.close() })
  const control = o.control ?? new AbortController()
  const options = {
    signal: control.signal,
    onEvent(e: unknown) {
      events.push(e as Event)
      o.event?.(e as Event)
    },
  }
  const run = (input: unknown = "hi", extra: object = {}) => session.run(input as string, { ...options, ...extra })
  return { session, model, records, events, run, types: () => events.map(e => e.type).join(" ") }
}

export type Response = Awaited<ReturnType<Awaited<ReturnType<typeof fixture>>["run"]>>
export type Failure = Error & Pick<Response, "report"> & { code?: string }

export async function rejected(promise: Promise<unknown>) {
  try { await promise } catch (error) { return error as Failure }
  throw Error("Expected rejection")
}

export function report({ report }: Pick<Response, "report">, ...keys: string[]) {
  const counts = Object.entries(report.operationCounts).flatMap(([key, value]) =>
    keys.includes(key) && value.total
      ? [key + "=" + Object.entries(value).filter(([, n]) => n).map(([k, n]) => k + n).join(",")] : [])
  return [report.status, ...report.errors.map(e => e.code), ...counts].join(" ")
}

export async function settle(p: Promise<Response>) {
  try { return await p } catch (e) { return e as Failure }
}

export function bare(r: Response) {
  if (!("outcome" in r)) throw Error("Expected a direct session response")
  return r
}
