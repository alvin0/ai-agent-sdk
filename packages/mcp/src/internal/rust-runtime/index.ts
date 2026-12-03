export interface McpPolicy {
  setGeneration(active: boolean): number
  acceptsGeneration(token: number): boolean
  close(): void
  markConnected(at: number): void
  readonly reconnectAttempts: number
  reconnectNeedsTime(timerPending: boolean): boolean
  planReconnect(timerPending: boolean, now: number): number
}

export interface McpRuntime {
  mcpCatalogPlan(words: Uint32Array): Uint32Array
  readonly McpPolicy: new (
    enabled: boolean, initialDelayMs: number, maxDelayMs: number, maxAttempts: number,
  ) => McpPolicy
}

type McpBackend = 'native' | 'wasm'
let current: {
  readonly backend: McpBackend
  readonly binding: McpRuntime
  readonly canFinalizeWasm: boolean
} | undefined

export function getMcpRuntime(): McpRuntime | undefined {
  return current?.binding
}

export function getPersistentMcpRuntime(): McpRuntime | undefined {
  if (current?.backend === 'wasm'
    && (!current.canFinalizeWasm || typeof FinalizationRegistry !== 'function')) return undefined
  return current?.binding
}

export function rustRuntimeBackend(): McpBackend | undefined {
  return current?.backend
}

export function installRustRuntime(
  backend: McpBackend, binding: McpRuntime, canFinalizeWasm = typeof FinalizationRegistry === 'function',
): void {
  if (current?.backend === 'native') return
  current = { backend, binding, canFinalizeWasm }
}
