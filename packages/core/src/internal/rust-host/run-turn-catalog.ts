import { TurnFacts as Fact } from "./run-guard-limits.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { ToolRegistry, type ToolCatalog } from "../../agent/tool/registry.ts"
import { captured } from "../../agent/tool/callback-binding.ts"
import { registryTable } from "./run-catalog-capabilities.ts"
import { catalogIdentities } from "./tool-identities.ts"
import { toolEntries } from "./tool-host-contract.ts"
import { modelRequestLimit, programRequestWidths } from "./run-model-input.ts"
import { toolSchema } from "./run-request.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { Catalog, Options, Pinned, Plan, Prepared } from "./run-turn-prepare.ts"

type Snapshot = ReturnType<NonNullable<Catalog["captureRequestCatalog"]>>
type Mode = Snapshot["mode"]
type Source = ToolCatalog & { experimentalForRequest?(signal: AbortSignal): ToolCatalog | undefined }
type Delivery = Catalog["delivery"] & {
  refresh: boolean; capture: boolean; measurePinned: boolean; filter: boolean; question?: string
}

const { names, schemas, executionMode } = ToolRegistry.prototype

function custom(source: ToolCatalog) {
  if ("experimentalForRequest" in source) return true
  const keys = ["names", "schemas", "executionMode"]
  if (keys.some(key => Object.hasOwn(source, key))) return true
  const original = ToolRegistry.prototype
  return original.names !== names || original.schemas !== schemas || original.executionMode !== executionMode
}

// A safe pin cannot hold an uncaptured tool or bypass a caller-supplied method.
export function pinCatalog(source?: ToolCatalog, prior?: Prepared) {
  const table = registryTable(source, true)
  if (!table || custom(source!)) return
  let same = prior?.catalog.length === table.size
  let index = 0
  for (const tool of table.values()) {
    if (!captured.has(tool)) return
    if (same) same = prior!.catalog[index++] === tool
  }
  return same ? prior!.pinned : new Map(table)
}

function customMode(catalog: ToolCatalog): Mode {
  return (tool, args) => {
    const method = catalog.executionMode
    if (method === executionMode) {
      const table = catalogIdentities.get(catalog)
      const current = table instanceof Map ? table.get(tool.name) as ToolDefinition | undefined : undefined
      if (current !== undefined && captured.has(current)) return toolEntries().classify(current, args) as boolean
    }
    return method.call(catalog, tool.name, args)
  }
}

function currentTools(table: Pinned, source: Source | undefined, signal: AbortSignal) {
  if (table) return {
    tools: Array.from(table.values()), schemas: Array.from(table.values(), toolSchema),
    mode: toolEntries().classify as Mode,
  }
  if (source === undefined) return { tools: [], schemas: [], mode: () => "exclusive" as const }
  const catalog = source.experimentalForRequest?.(signal) ?? source
  const tools = []
  for (const name of catalog.names()) {
    const tool = catalog.get(name)
    if (tool !== undefined) tools.push(tool)
  }
  return { tools, schemas: catalog.schemas(), mode: customMode(catalog) }
}

function joined(prepared: Prepared, granted: Delivery, schemas: ReturnType<typeof currentTools>["schemas"]) {
  const existing = new Set(schemas.map(schema => schema.name))
  const extras = prepared.pinned ? prepared.all.slice(prepared.catalog.length) : prepared.all
  return [...schemas, ...granted.filter ? extras.filter(schema => !existing.has(schema.name)) : extras]
}

function disclosure(plan: Plan, prepared: Prepared, delivery: Delivery) {
  const { request, catalog, all } = prepared
  const { requestBytes } = plan.execution
  function widths(tools: ToolDefinition[], modelTools: Prepared["all"], base: Prepared["request"]) {
    const names = tools.map(tool => tool.name)
    if (requestBytes !== undefined && delivery.question) names.push(delivery.question)
    return programRequestWidths(requestBytes, base, modelTools, names, plan.forcedSystem)
  }
  const fixed = delivery.measurePinned ? widths(catalog, all, request) : undefined
  const limit = fixed?.requestLimit ?? modelRequestLimit(requestBytes, request, plan.forcedSystem)
  function current(slots: ReturnType<typeof currentTools>) {
    const allSchemas = joined(prepared, delivery, slots.schemas)
    const { tools: _tools, ...base } = request
    const sized = allSchemas.length ? { ...base, tools: allSchemas } : base
    const sizes = delivery.filter ? widths(slots.tools, allSchemas, sized)
      : { requestLimit: modelRequestLimit(requestBytes, sized, plan.forcedSystem) }
    return { ...slots, allSchemas, ...sizes }
  }
  return { limit, fixed, current }
}

const grants = new Map<number, Delivery>()
function grant(source: Options["tools"], plan: Plan, pinned: Pinned) {
  const { inline, exact } = plan.execution
  const mask = Number(inline) * Fact.inline | Number(exact) * Fact.exact | Number(pinned !== undefined) * Fact.pinned
    | Number(plan.programs !== undefined) * Fact.programs | Number(source != null) * Fact.source
    | Number(plan.ask) * Fact.ask
  let result = grants.get(mask)
  if (!result) {
    result = JSON.parse(effectReceipt<string>("turnCatalog", mask)) as Delivery
    grants.set(mask, result)
  }
  return result
}

export function turnTools(source: Options["tools"], plan: Plan, prepared: Prepared): Catalog {
  const { pinned, catalog, schemas, all } = prepared
  const delivery = grant(source, plan, pinned)
  const { fixed, limit, current } = disclosure(plan, prepared, delivery)
  let table = pinned
  function capture(signal: AbortSignal) {
    if (pinned) {
      table = pinCatalog(source, prepared)
      if (table === pinned && fixed) return { tools: catalog, schemas, mode: toolEntries().classify as Mode,
        allSchemas: all, ...fixed }
    }
    return current(currentTools(table, source, signal))
  }
  return { capture: delivery.capture || undefined, limit, delivery,
    // Program receipts carry the current producer identity, even while a
    // request or a suspended child holds a snapshot of the catalog.
    source: name => source?.get(name),
    plainSource: name => registryTable(source, true)?.get(name),
    captureRequestCatalog: delivery.refresh ? capture : undefined }
}
