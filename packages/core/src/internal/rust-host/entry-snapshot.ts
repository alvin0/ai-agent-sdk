// Own-data graph capture. A singleton tuple is a node reference, [] is
// an unread accessor, [null] explicit undefined and {} a live handle. The JS view carries identities.
// Iterative traversal preserves aliases and cycles without invoking toJSON.
interface Layout {
  elementCapture?: ReadonlyMap<string, (value: never) => unknown>
  tagFunctions?: boolean
  members?: ReadonlyMap<string, readonly string[]>
  arrays?: ReadonlySet<string>
  opaque: ReadonlySet<string>
  shallow: ReadonlySet<string>
  receivers: ReadonlySet<string>
  descriptors: ReadonlySet<PropertyKey>
  symbols: readonly symbol[]
  brands: readonly ((object: object) => boolean)[]
}

interface Work {
  capture?: ((value: never) => unknown) | undefined
  id: number
  brand: number
  view: object
  data: boolean
  shallow: boolean
  bind: boolean
  members?: readonly string[] | undefined
}

interface Capture { input: object; keys: readonly PropertyKey[]; layout: Layout; seen: Map<object, Work> }
type Fields = Record<string, unknown>
type Key = string | symbol

const listed: PropertyDescriptor = { enumerable: true }

function fieldName(key: Key, symbols: readonly symbol[]): string {
  if (typeof key === 'symbol') return '\0s' + symbols.indexOf(key)
  return key.startsWith('\0') ? '\0' + key : key
}

function retainedValue(value: unknown, source: object, job: Work): unknown {
  const retained = job.capture && value != null ? job.capture(value as never) : value
  return typeof value === 'function' && job.bind ? value.bind(source) : retained
}

/** The packet of a value that opens no node. */
function leaf(value: unknown, tagFunctions?: boolean): unknown {
  if (typeof value === 'function') return tagFunctions ? { callable: true } : {}
  if (value === null || typeof value === 'string' || Number.isFinite(value) || typeof value === 'boolean') return value
  return value === undefined ? [null] : {}
}

/** Whether a value becomes a node of its own. A live handle stays with its owner. */
function opensNode(value: unknown, name: string, source: object, job: Work,
  { input, layout }: Capture): value is object {
  if (value === null || typeof value !== 'object' || job.shallow) return false
  if (source !== input) return true
  return !layout.opaque.has(name) && !(layout.arrays?.has(name) && !Array.isArray(value))
}

function nodeOf(value: object, key: Key, name: string, job: Work, { layout, seen }: Capture): Work {
  const known = seen.get(value)
  if (known) return known
  const node: Work = {
    id: seen.size, brand: layout.brands.findIndex(test => test(value)), view: Array.isArray(value) ? [] : {},
    capture: layout.elementCapture?.get(name), members: layout.members?.get(name),
    data: job.data || layout.descriptors.has(key), shallow: layout.shallow.has(name),
    bind: job.bind || layout.receivers.has(name),
  }
  seen.set(value, node)
  return node
}

const hidden = (descriptor: PropertyDescriptor, key: Key, job: Work) =>
  !job.data && !descriptor.enumerable && typeof key === 'string'

const viewOf = (node: Work, value: unknown) => node.brand < 0 ? node.view : value

function captureField(source: object, job: Work, fields: Fields, key: Key, state: Capture): void {
  const descriptor = job.members ? listed : Object.getOwnPropertyDescriptor(source, key)
  if (!descriptor || hidden(descriptor, key, job)) return
  const name = fieldName(key, state.layout.symbols)
  if (job.data && !('value' in descriptor)) { fields[name] = []; return }
  const value: unknown = job.data ? descriptor.value : Reflect.get(source, key)
  const retained = retainedValue(value, source, job)
  const node = opensNode(value, name, source, job, state) ? nodeOf(value, key, name, job, state) : undefined
  fields[name] = node ? [node.id] : leaf(value, state.layout.tagFunctions)
  Object.defineProperty(job.view, key, { value: node ? viewOf(node, value) : retained, enumerable: true })
}

const fieldKeys = (source: object, job: Work, { input, keys }: Capture): readonly PropertyKey[] =>
  job.members ?? (source === input ? keys : Reflect.ownKeys(source))

function captureRow(source: object, job: Work, state: Capture): unknown {
  const fields = Object.create(null) as Fields
  const length = Array.isArray(source) ? source.length : null
  for (const key of fieldKeys(source, job, state)) {
    if (length === null || key !== 'length') captureField(source, job, fields, key as Key, state)
  }
  if (length !== null && Array.isArray(job.view)) job.view.length = length
  Object.freeze(job.view)
  return [length, job.brand < 0 ? null : job.brand, fields]
}

export function entrySnapshot<T extends object>(input: T, purpose: unknown, layout: Layout,
  keys = Reflect.ownKeys(input)) {
  const describe = (view: T): unknown => typeof purpose === "function" ? purpose(view) : purpose
  if (!keys.length) return { value: Object.freeze({}) as T,
    packet: JSON.stringify({ purpose: describe({} as T), nodes: [[null, null, {}]] }), empty: true }
  const root = {}
  const seen = new Map<object, Work>()
  seen.set(input, { id: 0, brand: -1, view: root, data: false, shallow: false, bind: false })
  const state = { input, keys, layout, seen }
  const nodes: unknown[] = []
  for (const [source, job] of seen) nodes.push(captureRow(source, job, state))
  return { value: root as T, packet: JSON.stringify({ purpose: describe(root as T), nodes }) }
}
