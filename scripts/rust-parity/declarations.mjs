import { readFileSync, readdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { API, SymbolFlags } from 'typescript/unstable/sync'

function entries(root) {
  return readdirSync(root, { withFileTypes: true }).filter(entry => entry.isDirectory()).flatMap(({ name }) => {
    const dir = resolve(root, name)
    const spec = JSON.parse(readFileSync(resolve(dir, 'package.json'), 'utf8'))
    // The internal testkit also has an explicit conformance milestone in the parity plan.
    if (spec.private && name !== 'testkit') return []
    if (root === 'rust/npm') {
      if (spec.exports !== './sdk.node') throw new Error(`Unknown carrier exports in ${dir}`)
      return [{ key: `native/${name}:sdk.node` }]
    }
    const result = Object.keys(spec.bin ?? {}).map(bin => ({ key: `${name}:bin/${bin}` }))
    for (const [path, target] of Object.entries(spec.exports)) {
      if (path === './package.json') result.push({ key: `${name}:package.json` })
      else if (target.types) result.push({ key: name + path.slice(1), file: resolve(dir, target.types) })
      else throw new Error(`Missing declaration for ${name} ${path}`)
    }
    return result
  })
}

// Inspect every union member. Querying a union itself returns only common properties.
function fields(checker, exported) {
  const symbol = exported.flags & SymbolFlags.Alias ? checker.getAliasedSymbol(exported) : exported
  const options = /(?:Options|Input|Config|Limits)$/
  if (!options.test(exported.name) && !options.test(symbol.name)) return []
  return objectFields(checker, checker.getDeclaredTypeOfSymbol(symbol))
}

function objectFields(checker, type) {
  const names = new Set()
  for (const part of type.isUnionType() ? type.getTypes() : [type]) {
    if (!(part.isObjectType() || part.isIntersectionType())) continue
    if (checker.isArrayType(part) || checker.isTupleType(part)) continue
    for (const member of checker.getPropertiesOfType(part)) names.add(member.name)
  }
  return [...names].sort()
}

function inspect({ checker, program }, { key, file }) {
  if (!file) return [key]
  const source = program.getSourceFile(file)
  const module = source && checker.getSymbolAtLocation(source)
  if (!module) throw new Error(`Build the package declarations first. Cannot load ${file}`)
  const exports = checker.getExportsOfModule(module)
  if (!exports.length) throw new Error(`No exports found in ${file}`)
  return exports.flatMap(symbol => {
    const name = `${key}:${symbol.name}`
    return [name, ...fields(checker, symbol).map(prop => `${name}.${prop}`)]
  })
}

export function declarations() {
  const api = new API()
  try {
    const config = resolve('scripts/rust-parity/tsconfig.json')
    const project = api.updateSnapshot({ openProjects: [config] }).getProject(config)
    return [...entries('packages'), ...entries('rust/npm')].flatMap(entry => inspect(project, entry)).sort()
  } finally {
    api.close()
  }
}
