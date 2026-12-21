import { ToolRegistry, type ToolCatalog } from "../../agent/tool/registry.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { ToolSchema } from "../../contract/index.ts"

import { captured } from "../../agent/tool/callback-binding.ts"
import { catalogIdentities } from "./tool-identities.ts"
import { concurrency } from "./run-engine-tools.ts"

const { get: lookup, executionMode: registryMode } = ToolRegistry.prototype

/** Only a concrete registry exposes a JS closure table. A custom get()
 * must still be called at dispatch, including overrides installed mid-turn. */
export function registryTable(catalog?: ToolCatalog, direct = false): ReadonlyMap<string, ToolDefinition> | undefined {
  if (!catalog || Object.getPrototypeOf(catalog) !== ToolRegistry.prototype) return undefined
  if (direct && (Object.hasOwn(catalog, "get") || ToolRegistry.prototype.get !== lookup)) return undefined
  return catalogIdentities.get(catalog) as ReadonlyMap<string, ToolDefinition> | undefined
}

/** Read capabilities supplied by the application, including its optional request pin. */
export function captureCatalogCapabilities(source: ToolCatalog, signal: AbortSignal) {
  const catalog = source.experimentalForRequest?.(signal) ?? source
  const tools: ToolDefinition[] = []
  for (const name of catalog.names()) {
    const tool = catalog.get(name)
    if (tool !== undefined) tools.push(tool)
  }
  const schemas: readonly ToolSchema[] = catalog.schemas()
  return { tools, schemas, mode(tool: ToolDefinition, args: unknown) {
    const method = catalog.executionMode
    // The built-in registry dispatches to the current callback, even after
    // a replacement during parsing. Custom modes retain their own receiver.
    const table = catalogIdentities.get(catalog)
    if (method === registryMode && table instanceof Map) {
      const current = table.get(tool.name) as ToolDefinition | undefined
      if (current !== undefined && captured.has(current)) return concurrency(current, args)
    }
    return method.call(catalog, tool.name, args)
  } }
}

// Dynamic program registries can replace callbacks between model requests.
// Keep this catalog policy charged until the registry owns callback origins.
export function programCallbacks(registry: ToolRegistry | undefined, defined: readonly ToolDefinition[],
  tools: readonly ToolDefinition[], runtime: readonly ToolDefinition[], staticCount: number) {
  return {
    trailing: staticCount + runtime.length,
    source(name: string) {
      const tool = tools.find(candidate => candidate.name === name)
      return !registry || !tool || defined.includes(tool) || runtime.includes(tool) ? tool : registry.get(name)
    },
    mode(tool: ToolDefinition, args: unknown) {
      return registry?.executionMode(tool.name, args) ?? (tool.isConcurrencySafe?.(args) === true)
    },
  }
}
