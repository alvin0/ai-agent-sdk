import { inputHost } from "./run-model-input.ts"
import { ToolRegistry } from "../../agent/tool/registry.ts"
import { captured } from "../../agent/tool/callback-binding.ts"
import { registryTable } from "./run-catalog-capabilities.ts"
import { catalogIdentities } from "./tool-identities.ts"

import { effectReceipt } from "./run-effect-binding.ts"

// Preserve the original prototype identities across later user overrides.
const { names, schemas, executionMode } = ToolRegistry.prototype
export const catalogPorts = {
  names, schemas, executionMode, ToolRegistry, captured, registryTable,
  catalogIdentities, inputHost,
}

export function pinTurnCatalog(source: unknown) {
  return effectReceipt("pinTurn", { source, host: catalogPorts })
}
