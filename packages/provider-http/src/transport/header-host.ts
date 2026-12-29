import { policy } from './policy.ts'
import type { HeaderLayer, HeaderLayerInput, HeaderMergeResult } from './header-layers.ts'

type Handles = Record<string, number>
type Fields = { name: string; handle?: number; length?: number } | 'accessor' | 'symbol'
type Layer = { layer: HeaderLayer; headers: Handles }
type Key = 'transport' | 'attribution' | 'protocol' | 'route' | 'model' | 'agent'

function slot(values: string[], headers: object, key: PropertyKey): Fields {
  if (typeof key !== 'string') return 'symbol'
  const descriptor = Object.getOwnPropertyDescriptor(headers, key)
  if (!descriptor || !('value' in descriptor)) return 'accessor'
  const name = key.toLowerCase()
  const value: unknown = descriptor.value
  if (typeof value !== 'string' || /[\r\n\0]/.test(value)) return { name }
  return { name, handle: values.push(value) - 1, length: value.length }
}

function facts(input: HeaderLayerInput, values: string[]) {
  const { layer, headers } = input
  if (!headers || typeof headers !== 'object' || Array.isArray(headers)) return { layer, fields: 'record' }
  const prototype = Object.getPrototypeOf(headers)
  if (prototype !== Object.prototype && prototype !== null) return { layer, fields: 'plain' }
  return { layer, fields: Reflect.ownKeys(headers).map(key => slot(values, headers, key)) }
}

function restore(values: string[], handles: Handles) {
  const record = Object.create(null) as Record<string, string>
  for (const [key, index] of Object.entries(handles)) record[key] = values[index]!
  return Object.freeze(record)
}

export function isSensitiveHeaderName(name: string): boolean {
  return policy('sensitiveName', [typeof name === 'string' ? name : null])
}

export function captureHeaderLayer(input: HeaderLayerInput): HeaderLayerInput {
  const values: string[] = []
  const packet = policy<Layer>('captureHeaders', [facts(input, values)])
  return Object.freeze({ layer: packet.layer, headers: restore(values, packet.headers) })
}

export function configuredHeaderLayers(
  prepare: () => void, source: (key: string, layer: HeaderLayer) => HeaderLayerInput,
): readonly HeaderLayerInput[] {
  const values: string[] = []
  const layers = policy<[HeaderLayer, Handles][]>('configuredHeaders', null, {
    prepare,
    source: ([key, layer]: [Key, HeaderLayer]) => facts(source(key, layer), values),
  })
  return layers.map(([layer, handles]) => Object.freeze({ layer, headers: restore(values, handles) }))
}

/** Resolve ownership and collision order on slots, keeping every header value in JS. */
export function mergeHeaderLayers(layers: readonly HeaderLayerInput[]): HeaderMergeResult {
  const values: string[] = []
  const packet = policy<{ headers: Handles; sensitiveHeaderNames: string[] }>(
    'mergeHeaders', [layers.map(layer => facts(layer, values))],
  )
  return Object.freeze({
    headers: restore(values, packet.headers), sensitiveHeaderNames: Object.freeze(packet.sensitiveHeaderNames),
  })
}
