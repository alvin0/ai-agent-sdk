import type { HttpProviderOptions } from './http-options.ts'

type Layout = {
  required: string[]; callbacks: string[]; data: string[]; plain: string[]; publish: string[]
}
type Check = (key: string, value: unknown, owner?: unknown) => unknown
type Hooks = {
  createHttpProvider(options: HttpProviderOptions<object>): unknown
  isDefinedProtocol(value: unknown): boolean
}

function capture(source: object, key: string, required: boolean) {
  const descriptor = Object.getOwnPropertyDescriptor(source, key)
  if (descriptor === undefined) {
    if (required) throw new TypeError('Missing ' + key)
    return
  }
  if (!('value' in descriptor)) throw new TypeError(key + ' must not be an accessor')
  return descriptor.value as unknown
}

function method(source: object, key: string, check: Check) {
  const fn = capture(source, key, false)
  if (fn === undefined) return
  if (typeof fn !== 'function') throw new TypeError(key + ' must be a function')
  const bound = (...args: unknown[]): unknown => Reflect.apply(fn, source, args)
  return key === 'discoverModels' ? check(key, bound) : bound
}

/** The core supplies the capture order. Traps, callback receivers and opaque values stay local. */
export function installDescriptor(layout: Layout, check: Check, hooks: Hooks) {
  const plain = new Set(layout.plain)
  const protocols = new WeakMap<object, unknown>()
  function protocol(value: unknown) {
    if (!hooks.isDefinedProtocol(value)) return check('protocol', value)
    const key = value as object
    if (!protocols.has(key)) protocols.set(key, check('protocol', value))
    return protocols.get(key)
  }
  function required(source: object) {
    const out: Record<string, unknown> = {}
    let base: URL | undefined
    for (const key of layout.required) {
      const value = capture(source, key, true)
      if (key === 'baseUrl') {
        base = check(key, value) as URL
        out[key] = base.href
      } else out[key] = key === 'protocol' ? protocol(value) : check(key, value, base)
    }
    return out
  }
  return function install(source: object) {
    const out = required(source)
    const fields = Object.create(null) as Record<string, unknown>
    for (const key of layout.callbacks) fields[key] = method(source, key, check)
    for (const key of layout.data) {
      const value = capture(source, key, false)
      if (value !== undefined) fields[key] = plain.has(key) ? value : check(key, value, source)
    }
    for (const key of layout.publish) {
      if (fields[key] !== undefined) out[key] = fields[key]
    }
    return hooks.createHttpProvider(out as unknown as HttpProviderOptions<object>)
  }
}
