export interface SandboxRustRuntime {
  sandboxGrantPlan(words: Uint32Array, compareUnits: Uint16Array, baseline: number): Uint32Array
  sandboxNarrowAuthority(ceiling: number, requested: number): boolean
  sandboxResourceBreach(readExceeded: (fact: number) => boolean): number
}

type RustBackend = 'native' | 'wasm'
let current: { readonly backend: RustBackend; readonly binding: SandboxRustRuntime } | undefined

export function installRustRuntime(
  backend: RustBackend, binding: SandboxRustRuntime, _canFinalizeWasm?: boolean,
): void {
  if (current?.backend !== 'native') current = { backend, binding }
}

export function getSandboxRuntime(): SandboxRustRuntime | undefined {
  return current?.binding
}

export function rustRuntimeBackend(): RustBackend | undefined {
  return current?.backend
}

export function narrowsAuthority(ceiling: number, requested: number): boolean {
  return current?.binding.sandboxNarrowAuthority(ceiling, requested) ?? requested < ceiling
}

