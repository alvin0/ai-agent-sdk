import type { JsonObject } from '../../primitives/json.ts'
import type { JsonSnapshotLimits } from '../../primitives/json-snapshot.ts'
import { requireToolRuntime } from './rust-tool.ts'

export const reflection = {
  getOwnPropertyDescriptor: Object.getOwnPropertyDescriptor, getPrototypeOf: Object.getPrototypeOf,
  prototype: Object.prototype, create: Object.create, freeze: Object.freeze, ownKeys: Reflect.ownKeys,
  stringify: JSON.stringify, set: Reflect.set,
}

export function snapshotToolSchema(value: unknown, limits?: JsonSnapshotLimits): Readonly<JsonObject> {
  return captureSchema(value, limits) as Readonly<JsonObject>
}

export function captureSchema(value: unknown, limits?: JsonSnapshotLimits, definition?: object) {
  return requireToolRuntime().coreJsGlue('hostHelpers', ['toolSchema', [value, limits, definition], reflection])
}
