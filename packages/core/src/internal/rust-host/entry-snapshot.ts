// Own-data graph capture. A singleton tuple is a node reference, [] is
// an unread accessor, [null] explicit undefined and {} a live handle. The JS view carries identities.
// Iterative traversal preserves aliases and cycles without invoking toJSON.
interface Layout {
  elementCapture?: ReadonlyMap<string, (value: never) => unknown>
  tagFunctions?: boolean
  members?: ReadonlyMap<string, readonly string[]>
  /** Names that a node, and the nodes below it, also give when they come from a prototype. */
  inherited?: { get(name: string, root: object): readonly string[] | undefined }
  arrays?: ReadonlySet<string>
  opaque: ReadonlySet<string>
  shallow: ReadonlySet<string>
  /** Objects whose functions keep the caller's object as `this`. "" is the input itself. */
  receivers: ReadonlySet<string>
  descriptors: ReadonlySet<PropertyKey>
  symbols: readonly symbol[]
  /** A node that the view shows as the object of the caller, not as a copy. */
  live?(value: object, inherited?: readonly string[]): boolean
  brands: readonly ((object: object) => boolean)[]
}

interface Work {
  capture?: ((value: never) => unknown) | undefined
  id: number
  brand: number
  view: object
  live: boolean
  data: boolean
  shallow: boolean
  bind: boolean
  members?: readonly string[] | undefined
  inherited?: readonly string[] | undefined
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

/** What the view shows for a node, and the names that the node can inherit. */
function shownAs(value: object, name: string, job: Work, { input, layout }: Capture) {
  const inherited = layout.inherited?.get(name, input) ?? job.inherited
  return { inherited, live: layout.live?.(value, inherited) ?? false, view: Array.isArray(value) ? [] : {} }
}

function nodeOf(value: object, key: Key, name: string, job: Work, state: Capture): Work {
  const { layout, seen } = state
  const known = seen.get(value)
  if (known) return known
  const node: Work = {
    id: seen.size, brand: layout.brands.findIndex(test => test(value)), ...shownAs(value, name, job, state),
    capture: layout.elementCapture?.get(name), members: layout.members?.get(name),
    data: job.data || layout.descriptors.has(key), shallow: layout.shallow.has(name),
    bind: (job.bind && job.id > 0) || layout.receivers.has(name),
  }
  seen.set(value, node)
  return node
}

const hidden = (descriptor: PropertyDescriptor, key: Key, job: Work) =>
  !job.data && !descriptor.enumerable && typeof key === 'string'

/** The own keys of a source, then the given names that only its prototypes have. */
export function optionKeys(source: object, inherited: readonly string[] = []): readonly PropertyKey[] {
  const own = Reflect.ownKeys(source)
  const prototype: unknown = Object.getPrototypeOf(source)
  if (prototype === null || prototype === Object.prototype) return own
  return [...own, ...inherited.filter(name => !own.includes(name) && name in source)]
}

/** A wrapper looks up methods on the original receiver, even when the caller replaces a method. */
export function methodView<T extends object>(source: T, inherited?: readonly string[]): T {
  source = Object(source) as T
  const read = (key: PropertyKey) => {
    if (inherited && !inherited.includes(String(key)) && !Object.hasOwn(source, key)) return undefined
    const value: unknown = Reflect.get(source, key)
    return typeof value === "function" ? value.bind(source) : value
  }
  // The runtime freezes the captured view when it combines tool sources.
  const view = {} as T
  for (const key of Reflect.ownKeys(source)) {
    Object.defineProperty(view, key, {
      get: () => read(key), enumerable: Object.prototype.propertyIsEnumerable.call(source, key),
    })
  }
  return new Proxy(view, {
    get: (_, key) => read(key),
    has: (_, key) => Object.hasOwn(view, key) || key in source,
  })
}

function viewOf(node: Work, value: unknown, name: string, layout: Layout) {
  if (name === "hooks" && node.bind && node.inherited) {
    const live = methodView(value as object, node.inherited)
    if (!layout.tagFunctions) return live
    // Wrappers read named methods through the original object and spread the rest.
    return new Proxy(live, { get(target, key) {
      return Reflect.get(node.inherited?.includes(String(key)) ? target : node.view, key)
    } })
  }
  if (name === "lifecycleHooks" && node.inherited) return value
  return node.brand < 0 && !node.live ? node.view : value
}

function fieldOf(source: object, job: Work, key: Key): PropertyDescriptor | undefined {
  if (job.members) return listed
  return Object.getOwnPropertyDescriptor(source, key) ?? (!job.data && key in source ? listed : undefined)
}

function captureField(source: object, job: Work, fields: Fields, key: Key, state: Capture): void {
  const descriptor = fieldOf(source, job, key)
  if (!descriptor || hidden(descriptor, key, job)) return
  const name = fieldName(key, state.layout.symbols)
  if (job.data && !('value' in descriptor)) { fields[name] = []; return }
  const value: unknown = job.data ? descriptor.value : Reflect.get(source, key)
  const retained = retainedValue(value, source, job)
  const node = opensNode(value, name, source, job, state) ? nodeOf(value, key, name, job, state) : undefined
  fields[name] = node ? [node.id] : leaf(value, state.layout.tagFunctions)
  Object.defineProperty(job.view, key,
    { value: node ? viewOf(node, value, name, state.layout) : retained, enumerable: true })
}

const fieldKeys = (source: object, job: Work, { input, keys }: Capture): readonly PropertyKey[] =>
  job.members ?? (source === input ? keys : optionKeys(source, job.inherited))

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

// Capture the common single opaque option with the same descriptor and receiver
// reads as captureField. Its value never opens a node or enters the cached plan.
function registryRow<T extends object>(input: T, describe: (view: T) => unknown) {
  const descriptor = Object.getOwnPropertyDescriptor(input, "registry") ?? ("registry" in input ? listed : undefined)
  if (!descriptor?.enumerable) return { value: Object.freeze({}) as T,
    packet: JSON.stringify({ purpose: describe({} as T), nodes: [[null, null, {}]] }) }
  const registry: unknown = Reflect.get(input, "registry")
  const value = Object.freeze({ registry }) as T
  const packet = JSON.stringify({ purpose: describe(value), nodes: [[null, null, { registry: leaf(registry) }]] })
  return { value, packet, reusable: typeof registry === "object" && registry !== null }
}

export function entrySnapshot<T extends object>(input: T, purpose: unknown, layout: Layout,
  keys: readonly PropertyKey[] = Reflect.ownKeys(input), registryOnly = false) {
  const describe = (view: T): unknown => typeof purpose === "function" ? purpose(view) : purpose
  if (!keys.length) return { value: Object.freeze({}) as T,
    packet: JSON.stringify({ purpose: describe({} as T), nodes: [[null, null, {}]] }), empty: true }
  if (registryOnly && keys.length === 1 && keys[0] === "registry" && !Array.isArray(input)) {
    return registryRow(input, describe)
  }
  const root = {}
  const seen = new Map<object, Work>()
  seen.set(input, { id: 0, brand: -1, view: root, live: false, data: false, shallow: false,
    bind: layout.receivers.has("") })
  const state = { input, keys, layout, seen }
  const nodes: unknown[] = []
  for (const [source, job] of seen) nodes.push(captureRow(source, job, state))
  return { value: root as T, packet: JSON.stringify({ purpose: describe(root as T), nodes }) }
}
