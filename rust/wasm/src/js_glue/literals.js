const defineTemplateField = Object.defineProperty

export function recordTemplate(keys) {
  const template = {}
  const descriptor = { __proto__: null, value: undefined, enumerable: true, writable: true, configurable: true }
  for (let i = 0; i < keys.length; ++i) defineTemplateField(template, keys[i], descriptor)
  return { keys, template }
}

// The spread creates all own data properties before the first assignment.
// Use the original list even for duplicate and numeric keys.
export function cloneRecord({ keys, template }, a, b, c, d, e, f, g, h) {
  const result = { ...template }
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

export function cloneWideRecord({ keys, template }, values) {
  const result = { ...template }
  for (let i = 0; i < keys.length; ++i) result[keys[i]] = values[i]
  return result
}
