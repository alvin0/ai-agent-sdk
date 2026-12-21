import { sessionFlow } from "./session-flow.ts"
import { agentPolicy } from "./agent-policy.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import type { ToolSchema } from "../../contract/index.ts"
import type { JsonValue } from "../../primitives/index.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { ToolCatalog } from "../../agent/tool/registry.ts"
import { deepFreeze } from "../../primitives/index.ts"

export type SharedStoreTool = "boardChannels" | "boardPost" | "boardAppend" | "boardSubscribe" | "boardList" | "boardRead" | "memoryRead" | "memoryNote"
export type TeamControlKind = SharedStoreTool | "taskCreate" | "taskList" | "taskUpdate" | "spawn" | "spawnBatch" | "close" | "send" | "list" | "message" | "followup" | "wait" | "result" | "progress"
type Descriptor = { schema: ToolSchema; tool: TeamControlKind; budgetExempt?: true; concurrent?: true; handler: "progress" | "control" }
type InvokeControl = (tool: TeamControlKind, args: unknown, signal: AbortSignal) => Promise<JsonValue>

type ProgressControl = { parse(args: unknown): unknown; execute(args: unknown): JsonValue }

export function decodeTeamControls(encoded: string, execute: InvokeControl, progress?: ProgressControl, parse?: (tool: TeamControlKind, raw: unknown) => unknown): readonly ToolDefinition[] {
  return hydrate(JSON.parse(encoded) as Descriptor[], execute, progress, parse)
}

function hydrate(rows: Descriptor[], execute: InvokeControl, progress?: ProgressControl, parse?: (tool: TeamControlKind, raw: unknown) => unknown) {
  const { block, emptyResult } = queueBindings().catalog
  return deepFreeze(rows.map(({ tool, budgetExempt, concurrent, handler, schema }): ToolDefinition => {
    const control: Required<Pick<ToolDefinition, "parse" | "execute">> = {
      parse: raw => parse === undefined ? raw : parse(tool, raw),
      execute: (args, context) => execute(tool, args, context.signal),
    }
    const callbacks = { progress, control }[handler]!
    return {
      ...schema, ...(budgetExempt && { budgetExempt }),
      parse: callbacks.parse, execute: callbacks.execute,
      ...(concurrent && { isConcurrencySafe: () => concurrent }),
      render: value => [{ type: block, text: JSON.stringify(value ?? emptyResult) }],
    }
  }))
}

const attached = new WeakMap<AgentSession, object>()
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

function catalogHost() {
  return {
    attached, agentPolicy,
    refresh(encoded: string, execute: InvokeControl, progress?: ProgressControl) {
      const rows = JSON.parse(encoded) as Descriptor[]
      const byName = new Map(hydrate(rows, execute, progress).map(definition => [definition.name, definition]))
      return { encoded, byName, schemas: deepFreeze(rows.map(({ schema }) => schema)) }
    },
    current: (call: Call) => ({ ...methods(call), experimentalForRequest(signal: AbortSignal) { return call("request", signal) } }),
    snapshot: (call: Call, names: string[], schemas: ToolSchema[]) => ({ ...methods(call), names: () => names, schemas: () => schemas }),
    keys: (map: Map<string, unknown>) => [...map.keys()],
    schemaNames: (rows: ToolSchema[]) => rows.map(value => value.name),
    select: (values: unknown[], indices: number[]) => indices.map(i => values[i]),
    project: (application: unknown[], controls: unknown[]) => Object.freeze([application, controls].flat()),
  }
}

export function attachTeamCatalog(
  owner: AgentSession, entries: () => string, execute: InvokeControl, allowed?: readonly string[], progress?: ProgressControl,
): void {
  attached.set(owner, { entries, execute, allowed, progress })
}

export function managedSessionCatalog(owner: AgentSession, application: ToolCatalog | undefined): ToolCatalog | undefined {
  return sessionFlow(catalogHost, "teamCatalog", owner, application)
}
