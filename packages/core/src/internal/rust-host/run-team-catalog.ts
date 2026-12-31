import type { ControlTicket, TeamEngine } from "./run-ports.ts"
import { sessionFlow } from "./session-flow.ts"
import { agentPolicy } from "./agent-policy.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import type { ToolSchema } from "../../contract/index.ts"
import type { JsonValue } from "../../primitives/index.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { ToolCatalog } from "../../agent/tool/registry.ts"
import { deepFreeze } from "../../primitives/index.ts"

export type SharedStoreTool = "boardChannels" | "boardPost" | "boardAppend" | "boardSubscribe" | "boardList"
  | "boardRead" | "memoryRead" | "memoryNote"
export type TeamControlKind = SharedStoreTool | "taskCreate" | "taskList" | "taskUpdate" | "spawn" | "spawnBatch"
  | "close" | "send" | "list" | "message" | "followup" | "wait" | "result" | "progress"
type Descriptor = { schema: ToolSchema; tool: TeamControlKind; budgetExempt?: true; concurrent?: true;
  indent: number | null; handler: "progress" | "control" }
type InvokeControl = (tool: TeamControlKind, args: unknown, signal: AbortSignal) => Promise<JsonValue>

type ProgressControl = { parse(args: unknown): unknown; execute(args: unknown): JsonValue }

export function decodeTeamControls(encoded: string, execute: InvokeControl, progress?: ProgressControl,
  parse?: (tool: TeamControlKind, raw: unknown) => unknown): readonly ToolDefinition[] {
  return hydrate(JSON.parse(encoded) as Descriptor[], execute, progress, parse)
}

function hydrate(rows: Descriptor[], execute: InvokeControl, progress?: ProgressControl,
  parse?: (tool: TeamControlKind, raw: unknown) => unknown) {
  const { block, emptyResult } = queueBindings().catalog
  return deepFreeze(rows.map(({ tool, budgetExempt, concurrent, handler, schema, indent }): ToolDefinition => {
    const control: Required<Pick<ToolDefinition, "parse" | "execute">> = {
      parse: raw => parse === undefined ? raw : parse(tool, raw),
      execute: (args, context) => execute(tool, args, context.signal),
    }
    const callbacks = { progress, control }[handler]!
    return {
      ...schema, ...(budgetExempt && { budgetExempt }),
      parse: callbacks.parse, execute: callbacks.execute,
      ...(concurrent && { isConcurrencySafe: () => concurrent }),
      render: value => [{ type: block, text: JSON.stringify(value ?? emptyResult, null, indent ?? undefined) }],
    }
  }))
}

export const attached = new WeakMap<AgentSession, object>()
type Call = <T>(operation: string, ...args: unknown[]) => T
function methods(call: Call) {
  return {
    get: (name: string) => call("get", name),
    has: (name: string) => call("has", name),
    names: () => call("names"),
    schemas: () => call("schemas"),
    executionMode: (name: string, args: unknown) => call("mode", name, args),
  }
}

type Lead = { engine: TeamEngine; member: number; execute: InvokeControl; progress?: ProgressControl
  entries(): string; current?: View }
type View = { encoded: string; byName: Map<string, ToolDefinition>; schemas: readonly ToolSchema[] }
const tickets = new WeakMap<object, ControlTicket>()

function parser({ engine, member }: Lead) {
  return (tool: TeamControlKind, raw: unknown) => {
    const ticket = engine.prepareControl(member, JSON.stringify([tool, raw]))
    const args = JSON.parse(ticket.arguments()) as object
    tickets.set(args, ticket)
    return args
  }
}

/** Only the object returned by parse owns the prepared request. */
export function startControl(engine: TeamEngine, member: number, args: unknown, input: string) {
  const ticket = tickets.get(args as object)
  if (ticket === undefined) return engine.startControl(member, input)
  tickets.delete(args as object)
  try { return ticket.start(input) }
  finally { ticket.free?.() }
}

function refresh(lead: Lead) {
  const encoded = lead.entries()
  if (lead.current?.encoded === encoded) return lead.current
  const rows = JSON.parse(encoded) as Descriptor[]
  const tools = hydrate(rows, lead.execute, lead.progress, parser(lead))
  const byName = new Map(tools.map(definition => [definition.name, definition] as const))
  const schemas = deepFreeze(rows.map(({ schema }) => schema))
  return lead.current = { encoded, byName, schemas }
}

/** The program uses the same live definitions as the surrounding request. */
export function programRuntime(owner: AgentSession, runtime: readonly ToolDefinition[]) {
  const lead = attached.get(owner) as Lead | undefined
  return lead ? runtime.concat(Array.from(refresh(lead).byName.values())) : runtime
}

function catalogHost() {
  return {
    attached, agentPolicy, refresh,
    current: (call: Call) => ({ ...methods(call), experimentalForRequest(signal: AbortSignal) {
      return call("request", signal)
    } }),
    snapshot: (call: Call, names: string[], schemas: ToolSchema[]) =>
      ({ ...methods(call), names: () => names, schemas: () => schemas }),
    schemaNames: (rows: ToolSchema[]) => rows.map(value => value.name),
    select: (values: unknown[], indices: number[]) => indices.map(i => values[i]),
  }
}

export function managedSessionCatalog(owner: AgentSession, application: ToolCatalog | undefined): ToolCatalog
  | undefined {
  return sessionFlow(catalogHost, "teamCatalog", owner, application)
}
