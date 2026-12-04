import type { RuntimeAdapterRegistration } from './model-stream.ts'

export interface RegistryAdapterStore {
  get(route: string): RuntimeAdapterRegistration | undefined
  has(route: string): boolean
  set(route: string, registration: RuntimeAdapterRegistration): void
  delete(route: string): void
  values(): Iterable<RuntimeAdapterRegistration>
}

/** Adapter identity and registration order live in the same host-owned map. */
export function createRegistryAdapterStore(): RegistryAdapterStore {
  return new Map<string, RuntimeAdapterRegistration>()
}
