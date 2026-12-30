// A name can be re-exported by several entry points, or inherited by several option bags.
function names(groups) {
  return new Set(Object.values(groups ?? {}).flatMap(list => list.split(' ')))
}

function checkNames(row, declared, mapping) {
  if (!mapping || typeof mapping !== 'object' || Array.isArray(mapping)) throw new Error(`${row.id} requires a map`)
  for (const name of Object.keys(mapping)) {
    if (!declared.has(name)) throw new Error(`Unexpected counterpart ${row.id}.${name}`)
  }
  if (row.state !== 'done') return
  for (const name of declared) {
    if (!Object.hasOwn(mapping, name)) throw new Error(`Missing counterpart ${row.id}.${name}`)
  }
}

function reason(key, value) {
  if (Object.keys(value).length !== 1 || typeof value.js !== 'string' || !value.js.trim()) {
    throw new Error(`Missing JavaScript reason for ${key}`)
  }
  return value.js
}

function references(key, value, field) {
  const paths = Array.isArray(value) ? value : [value]
  if (!paths.length) throw new Error(`Empty Rust reference for ${key}`)
  for (const path of paths) {
    if (typeof path !== 'string' || !path) throw new Error(`Invalid Rust reference for ${key}`)
    if (field && !/[A-Z]\w*::[a-z]\w*$/.test(path)) {
      throw new Error(`${key} needs a setter or public field, got ${path}`)
    }
  }
  return paths
}

export function counterparts(row) {
  const fields = names(row.fields)
  const declared = new Set([...names(row.exports), ...fields])
  const { for: mapping = {} } = row
  checkNames(row, declared, mapping)
  const paths = new Set()
  const reasons = []
  for (const [name, value] of Object.entries(mapping)) {
    const key = `${row.id}.${name}`
    if (value && typeof value === 'object' && !Array.isArray(value)) {
      reasons.push(`${name} — ${reason(key, value)}`)
    } else {
      for (const path of references(key, value, fields.has(name))) paths.add(path)
    }
  }
  const count = Object.keys(mapping).length
  return { paths: [...paths], summary: [`${count}/${declared.size}`, ...reasons].join(' · ') }
}
