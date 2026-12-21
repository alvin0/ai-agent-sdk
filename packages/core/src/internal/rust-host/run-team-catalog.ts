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

const attached = new WeakMap<AgentSession, (application: ToolCatalog | undefined) => ToolCatalog>()

export function attachTeamCatalog(
  owner: AgentSession, entries: () => string, execute: InvokeControl, allowed?: readonly string[], progress?: ProgressControl,
): void {
  const { order, empty, requestSources } = queueBindings().catalog
  function project<T>(application: readonly T[], controls: readonly T[]) {
    const sources = { application, controls }
    return Object.freeze(order.flatMap(key => sources[key]))
  }
  let encoded: string | undefined
  let schemas: readonly ToolSchema[] = []
  let byName = new Map<string, ToolDefinition>()

  function refresh(): void {
    const current = entries()
    if (current === encoded) return
    const rows = JSON.parse(current) as Descriptor[]
    const definitions = hydrate(rows, execute, progress)
    byName = new Map(definitions.map(definition => [definition.name, definition]))
    schemas = deepFreeze(rows.map(({ schema }) => schema))
    encoded = current
  }

  function visible<T>(entries: readonly T[], key: (entry: T) => string): readonly T[] {
    if (allowed === undefined) return entries
    const indices = agentPolicy<number[]>("teamPortFacadeCatalog", [allowed, entries.map(key)])
    return indices.map(index => entries[index]!)
  }
  function bind(source: ToolCatalog | undefined, controls: ReadonlyMap<string, ToolDefinition>, view: readonly ToolSchema[]) {
    const application = (name: string) => visible([name], value => value).map(() => source)[0]
    return {
      get(name: string) {
        const value = application(name)?.get(name)
        const route = agentPolicy<string>("teamPortFacadeResolve", { operation: "get", application: value != null })
        return route === "application" ? value : controls.get(name)
      },
      has(name: string) {
        return agentPolicy<boolean>("teamPortFacadeResolve", {
          operation: "has", application: application(name)?.has(name), control: controls.has(name),
        })
      },
      names: () => project(visible(source?.names() ?? empty, value => value), [...controls.keys()]),
      schemas: () => project(visible(source?.schemas() ?? empty, value => value.name), view),
      executionMode(name: string, args: unknown) {
        const app = application(name)
        const mode = agentPolicy<"application" | "parallel" | "exclusive">("teamPortFacadeResolve", {
          operation: "mode", application: app?.has(name), concurrent: controls.get(name)?.isConcurrencySafe !== undefined,
        })
        return mode === "application" ? app!.executionMode(name, args) : mode
      },
    }
  }
  attached.set(owner, application => {
    function current() {
      refresh()
      return bind(application, byName, schemas)
    }
    return {
      get: name => current().get(name),
      has: name => current().has(name),
      names: () => current().names(),
      schemas: () => current().schemas(),
      executionMode: (name, args) => current().executionMode(name, args),
      experimentalForRequest(signal) {
        refresh()
        const sources = { request: application?.experimentalForRequest?.(signal), application }
        const source = requestSources.map(key => sources[key]).find(item => item != null)
        const snapshot = bind(source, byName, schemas)
        const names = snapshot.names()
        const descriptors = snapshot.schemas()
        return { ...snapshot, names: () => names, schemas: () => descriptors }
      },
    }
  })
}

export function managedSessionCatalog(owner: AgentSession, application: ToolCatalog | undefined): ToolCatalog | undefined {
  return attached.get(owner)?.(application) ?? application
}
