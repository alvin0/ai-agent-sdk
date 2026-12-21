import type { JsonObject } from '../../primitives/json.ts'
import type { JsonSnapshotLimits } from '../../primitives/json-snapshot.ts'
import { requireToolRuntime } from './rust-tool.ts'

const reflection = {
  getOwnPropertyDescriptor: Object.getOwnPropertyDescriptor, getPrototypeOf: Object.getPrototypeOf,
  prototype: Object.prototype, create: Object.create, freeze: Object.freeze, ownKeys: Reflect.ownKeys,
  stringify: JSON.stringify, set: Reflect.set,
}
type Publication = { kind: 'publish'; snapshotOutput: boolean; markControl: boolean }
type Definition = { facts: Uint32Array; invalid(): Error; output: boolean; control: boolean }

export function snapshotToolSchema(value: unknown, limits?: JsonSnapshotLimits): Readonly<JsonObject> {
  return captureSchema(value, limits).snapshot
}

export function captureSchema(value: unknown, limits?: JsonSnapshotLimits, behavior?: Definition) {
  return requireToolRuntime().coreJsGlue('hostHelpers', ['toolSchema', [value, limits, behavior], reflection]) as {
    snapshot: Readonly<JsonObject>; verdict: Publication
  }
}
