const defineTemplateField = Object.defineProperty
const ownKeys = Reflect.ownKeys

export function recordTemplate(keys) {
  const template = {}
  const descriptor = { __proto__: null, value: undefined, enumerable: true, writable: true, configurable: true }
  for (let i = 0; i < keys.length; ++i) defineTemplateField(template, keys[i], descriptor)
  return { keys, template }
}

// The spread creates all own data properties before the first assignment.
// Use the original list even for duplicate and numeric keys.
export function cloneRecord(shape, a, b, c, d, e, f, g, h) {
  return extendRecord({ ...shape.template }, shape, a, b, c, d, e, f, g, h)
}

// Strict mode raises the engine's own TypeError when an assignment fails.
export function extendRecord(result, { keys }, a, b, c, d, e, f, g, h) {
  result[keys[0]] = a
  if (keys.length > 1) result[keys[1]] = b
  if (keys.length > 2) result[keys[2]] = c
  if (keys.length > 3) result[keys[3]] = d
  if (keys.length > 4) result[keys[4]] = e
  if (keys.length > 5) result[keys[5]] = f
  if (keys.length > 6) result[keys[6]] = g
  if (keys.length > 7) result[keys[7]] = h
  return result
}

// The spread reads the source once, and its result has only own data fields.
export function spreadInto(target, source) {
  const copy = { ...source }
  const names = ownKeys(copy)
  const descriptor = { __proto__: null, value: undefined, enumerable: true, writable: true, configurable: true }
  for (let i = 0; i < names.length; ++i) {
    descriptor.value = copy[names[i]]
    defineTemplateField(target, names[i], descriptor)
  }
}

// A literal creates own elements even with inherited index setters.
export function shortList(count, a, b, c, d) {
  switch (count) {
    case 0: return []
    case 1: return [a]
    case 2: return [a, b]
    case 3: return [a, b, c]
    default: return [a, b, c, d]
  }
}

// Up to sixteen values per call. A rest parameter creates own elements even
// with inherited index setters. Define keeps that rule for the later groups.
export function valueList(list, count, ...values) {
  values.length = count
  if (list === undefined) return values
  const descriptor = { __proto__: null, value: undefined, enumerable: true, writable: true, configurable: true }
  for (let i = 0; i < count; ++i) {
    descriptor.value = values[i]
    defineTemplateField(list, list.length, descriptor)
  }
  return list
}

// The arrow function owns the state, so V8 can collect a callback together
// with a state that refers to it. It has no construct behavior.
export function bindVariadic(target, data, slots) {
  return (...args) => target(data, slots, args)
}

export function defineOwn(target, key, value) {
  defineTemplateField(target, key, { __proto__: null, value, enumerable: true, writable: true, configurable: true })
}

export function cloneWideRecord({ keys, template }, values) {
  const result = { ...template }
  for (let i = 0; i < keys.length; ++i) result[keys[i]] = values[i]
  return result
}

// Strict mode raises the engine's own TypeError when an assignment fails.
export function assignField(target, key, value) {
  target[key] = value
}

export function optionalField(target, key) {
  return target?.[key]
}

// One crossing for a type test. The order is the order of the Rust Type enum.
export function kindOf(value) {
  switch (typeof value) {
    case 'undefined': return 0
    case 'object': return value === null ? 1 : 5
    case 'boolean': return 2
    case 'number': return 3
    case 'string': return 4
    case 'function': return 6
    default: return 7
  }
}
