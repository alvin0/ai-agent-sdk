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

export function entrySnapshot<T extends object>(input: T, purpose: unknown, layout: Layout, keys = Reflect.ownKeys(input)) {
  const descriptor = (view: T): unknown => typeof purpose === "function" ? purpose(view) : purpose
  type Work = { capture?: ((value: never) => unknown) | undefined; id: number; brand: number; view: object; data: boolean; shallow: boolean; bind: boolean; members?: readonly string[] | undefined }
  if (!keys.length) return { value: Object.freeze({}) as T, packet: JSON.stringify({ purpose: descriptor({} as T), nodes: [[null, null, {}]] }), empty: true }
  const seen = new Map<object, Work>()
  const nodes: unknown[] = []
  const root = {}
  seen.set(input, { id: 0, brand: -1, view: root, data: false, shallow: false, bind: false })
  for (const [source, job] of seen) {
    const { view } = job
    const fields: Record<string, unknown> = Object.create(null)
    const length = Array.isArray(source) ? source.length : null
    nodes.push([length, job.brand < 0 ? null : job.brand, fields])
    for (const key of job.members ?? (source === input ? keys : Reflect.ownKeys(source))) {
      if (length !== null && key === 'length') continue
      const name = typeof key === 'symbol' ? '\0s' + layout.symbols.indexOf(key) : key.startsWith('\0') ? '\0' + key : key
      const descriptor = job.members ? {enumerable: true} : Object.getOwnPropertyDescriptor(source, key)
      if (!descriptor || (!job.data && !descriptor.enumerable && typeof key === 'string')) continue
      if (job.data && !('value' in descriptor)) { fields[name] = []; continue }
      const value: unknown = job.data ? (descriptor as PropertyDescriptor).value : Reflect.get(source, key)
      let retained = job.capture && value != null ? job.capture(value as never) : value
      if (typeof value === 'function') {
        if (job.bind) retained = value.bind(source)
        fields[name] = layout.tagFunctions ? { callable: true } : {}
      } else if (value !== null && typeof value === 'object' && !job.shallow && !(source === input && (layout.opaque.has(name) || layout.arrays?.has(name) && !Array.isArray(value)))) {
        let child = seen.get(value)
        if (!child) {
          child = { id: seen.size, brand: layout.brands.findIndex(test => test(value)), view: Array.isArray(value) ? [] : {},
            capture: layout.elementCapture?.get(name), members: layout.members?.get(name), data: job.data || layout.descriptors.has(key), shallow: layout.shallow.has(name), bind: job.bind || layout.receivers.has(name) }
          seen.set(value, child)
        }
        fields[name] = [child.id]
        retained = child.brand < 0 ? child.view : value
      } else if (value === null || typeof value === 'string' || typeof value === 'number' || typeof value === 'boolean') {
        fields[name] = value
      } else fields[name] = value === undefined ? [null] : {}
      Object.defineProperty(view, key, { value: retained, enumerable: true })
    }
    if (length !== null && Array.isArray(view)) view.length = length
    Object.freeze(view)
  }
  return { value: root as T, packet: JSON.stringify({ purpose: descriptor(root as T), nodes }) }
}
