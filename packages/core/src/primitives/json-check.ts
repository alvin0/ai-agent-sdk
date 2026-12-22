import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import type { JsonValue } from './json.ts'

export const reflection = {
  plain: Object.prototype, ownKeys: Reflect.ownKeys, getPrototypeOf: Object.getPrototypeOf,
  getOwnPropertyDescriptor: Object.getOwnPropertyDescriptor, symbol: (value: unknown) => typeof value === 'symbol',
}

export function isLosslessHistoryClone(value: unknown, clone: typeof structuredClone | undefined): boolean {
  if (clone === undefined) return false
  return requireRustRuntime().coreJsGlue('descriptorGraph', [value, reflection, 'clone', clone]) as boolean
}

export function isLosslessJsonValue(value: unknown): value is JsonValue {
  return requireRustRuntime().coreJsGlue('descriptorGraph', [value, reflection, 'validate']) as boolean
}

export function jsonDescriptorFacts(value: unknown, hostPrototype?: object): number {
  return requireRustRuntime().coreJsGlue('descriptorGraph', [value, reflection, 'facts', hostPrototype]) as number
}
