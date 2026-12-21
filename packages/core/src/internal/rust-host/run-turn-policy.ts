import type { Admission } from "./run-program-capabilities.ts"
import type { ToolSchema, ModelToolSchema } from "../../contract/index.ts"
import { toolSchema, type turnRequest } from "./run-request.ts"
import { captureCatalogCapabilities } from "./run-catalog-capabilities.ts"
import { modelRequestLimit, programRequestWidths } from "./run-model-input.ts"
import { concurrency } from "./run-engine-tools.ts"
import { ToolRegistry } from "../../agent/tool/registry.ts"
import type { RunTurnOptions } from "../../agent/loop/turn/types.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { captured } from "../../agent/tool/callback-binding.ts"
import { registryTable } from "./run-catalog-capabilities.ts"

// Pin ordinary registrations before the first pull. Preserve custom lookup,
// dispatch and per-request callbacks, including their original receiver.
const { names, schemas, executionMode } = ToolRegistry.prototype
export function pinTurnCatalog(source: RunTurnOptions["tools"], initial?: ReadonlyMap<string, ToolDefinition>, order?: readonly ToolDefinition[]) {
  const table = registryTable(source, true)
  if (!table || !source || "experimentalForRequest" in source
      || Object.hasOwn(source, "names") || Object.hasOwn(source, "schemas") || Object.hasOwn(source, "executionMode")
      || ToolRegistry.prototype.names !== names || ToolRegistry.prototype.schemas !== schemas
      || ToolRegistry.prototype.executionMode !== executionMode) return
  let same = order?.length === table.size
  let index = 0
  for (const tool of table.values()) {
    if (!captured.has(tool)) return
    if (same && order?.[index++] !== tool) same = false
  }
  return same ? initial : new Map(table)
}

type Catalog = {
  table: ReturnType<typeof registryTable>
  pinned: ReturnType<typeof pinTurnCatalog>
  programs: Admission["programs"]
  source: RunTurnOptions["tools"]
  catalog: ToolDefinition[]
  modelTools: ModelToolSchema[]
  schemas: ToolSchema[]
  request: ReturnType<typeof turnRequest>
  bytes: number
  forcedSystem: string | undefined
}

export function turnCatalog({ table, pinned, programs, source, catalog, modelTools, schemas, request, bytes, forcedSystem }: Catalog) {
  const dynamic = programs !== undefined || !table ? source : undefined
  let requestTools = pinned
  const fixedWidths = pinned && programs !== undefined
    ? programRequestWidths(bytes, request, modelTools, catalog.map(tool => tool.name), forcedSystem)
    : undefined
  return {
    capture: dynamic === undefined && programs === undefined ? undefined : true as const,
    limit: fixedWidths?.requestLimit ?? modelRequestLimit(bytes, request, forcedSystem),
    source: (name: string) => requestTools ? requestTools.get(name) : source?.get(name),
    plainSource: (name: string) => (requestTools ?? registryTable(source, true))?.get(name),
    captureRequestCatalog: dynamic === undefined && programs === undefined ? undefined : (signal: AbortSignal) => {
      // A program may reinstall a tool or replace a catalog method during
      // execution. Pin each new request, reusing widths only for identical
      // tools in the same order. Never bypass a custom catalog callback.
      if (pinned) requestTools = pinTurnCatalog(source, pinned, catalog)
      if (pinned && requestTools === pinned) return {
        tools: catalog, schemas, mode: concurrency, allSchemas: modelTools,
        ...fixedWidths,
      }
      const captured = requestTools ? {
        tools: Array.from(requestTools.values()), schemas: Array.from(requestTools.values(), toolSchema), mode: concurrency,
      } : dynamic === undefined
        ? { tools: [], schemas: [], mode: () => "exclusive" as const }
        : captureCatalogCapabilities(dynamic, signal)
      const capturedNames = new Set(captured.schemas.map(schema => schema.name))
      const extras = pinned ? modelTools.slice(catalog.length) : modelTools
      const allSchemas = programs === undefined ? [...captured.schemas, ...extras]
        : [...captured.schemas, ...extras.filter(schema => !capturedNames.has(schema.name))]
      const { tools: _previous, ...base } = request
      const sized = allSchemas.length === 0 ? base : { ...base, tools: allSchemas }
      return {
        ...captured, allSchemas,
        ...(programs === undefined ? { requestLimit: modelRequestLimit(bytes, sized, forcedSystem) }
          : programRequestWidths(bytes, sized, allSchemas, captured.tools.map(tool => tool.name), forcedSystem)),
      }
    },
  }
}
