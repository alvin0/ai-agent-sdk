import { ToolRegistry, type ToolCatalog } from "../../agent/tool/registry.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"

import { catalogIdentities } from "./tool-identities.ts"

const lookup = ToolRegistry.prototype.get

/** Only a concrete registry exposes a JS closure table. A custom get()
 * must still be called at dispatch, including overrides installed mid-turn. */
export function registryTable(catalog?: ToolCatalog, direct = false): ReadonlyMap<string, ToolDefinition> | undefined {
  if (!catalog || Object.getPrototypeOf(catalog) !== ToolRegistry.prototype) return undefined
  if (direct && (Object.hasOwn(catalog, "get") || ToolRegistry.prototype.get !== lookup)) return undefined
  return catalogIdentities.get(catalog) as ReadonlyMap<string, ToolDefinition> | undefined
}
