import { readFileSync, readdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { API, SignatureKind, SymbolFlags, TypeFlags } from 'typescript/unstable/sync'
import { SyntaxKind } from 'typescript/unstable/ast'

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

function visible(member) {
  const declaration = member.valueDeclaration?.resolve()
  const hidden = token => token.kind === SyntaxKind.PrivateKeyword
  return declaration?.name?.kind !== SyntaxKind.PrivateIdentifier && !declaration?.modifiers?.some(hidden)
}

// Include the distinct fields of every union arm. Branded primitives are not input records.
function properties(checker, type) {
  const parts = type.isUnionType() ? type.getTypes() : [type]
  return parts.flatMap(part => {
    if (!(part.isObjectType() || part.isIntersectionType())) return []
    if (part.isIntersectionType() && part.getTypes().some(t => t.flags & TypeFlags.Primitive)) return []
    if (checker.isArrayType(part) || checker.isTupleType(part)) return []
    return checker.getPropertiesOfType(part).filter(visible)
  })
}

function argumentsOf(checker, symbol) {
  const type = checker.getTypeOfSymbol(symbol)
  if (!type) return []
  const variants = type.isUnionType() ? type.getTypes() : [type]
  const signatures = variants.flatMap(part => [
    ...checker.getSignaturesOfType(part, SignatureKind.Call),
    ...checker.getSignaturesOfType(part, SignatureKind.Construct),
  ])
  return signatures.flatMap(signature => signature.getParameters().map(param => checker.getTypeOfSymbol(param)))
}

function inspect({ checker, program }, { key, file }) {
  if (!file) return [key]
  const source = program.getSourceFile(file)
  const module = source && checker.getSymbolAtLocation(source)
  if (!module) throw new Error(`Build the package declarations first. Cannot load ${file}`)
  const exports = checker.getExportsOfModule(module)
  if (!exports.length) throw new Error(`No exports found in ${file}`)
  return exports.map(exported => {
    const symbol = exported.flags & SymbolFlags.Alias ? checker.getAliasedSymbol(exported) : exported
    const type = checker.getDeclaredTypeOfSymbol(symbol)
    const members = properties(checker, type)
    const methods = symbol.flags & (SymbolFlags.Class | SymbolFlags.Interface)
      ? members.filter(member => member.flags & SymbolFlags.Method) : []
    if (symbol.flags & SymbolFlags.Class) {
      methods.push(...properties(checker, checker.getTypeOfSymbol(symbol)).filter(m => m.flags & SymbolFlags.Method))
    }
    return { key: key + ':' + exported.name, symbol, type, members, methods, name: exported.name }
  })
}

function declaredHere(type, exported) {
  const symbol = type.getSymbol()
  return exported.has(symbol?.id) || symbol?.declarations.some(d => d.path.includes('/packages/'))
}

function inputChildren(checker, type, exported) {
  if (type.isUnionType() || type.isIntersectionType()) return type.getTypes()
  if (type.isTypeParameter()) return [checker.getBaseConstraintOfType(type)]
  if (!type.isObjectType()) return []
  // An application-supplied callback receives SDK results. Neither side of its signature is a nested input.
  if (checker.getSignaturesOfType(type, SignatureKind.Call).length) return []
  const children = type.isTypeReference() ? [...checker.getTypeArguments(type)] : []
  // Containers expose their arguments, not e.g. the fields of Array.prototype.
  if (!declaredHere(type, exported)) return children
  for (const member of properties(checker, type)) {
    if (member.flags & SymbolFlags.Property) children.push(checker.getTypeOfSymbol(member))
  }
  return children
}

function inputs(checker, items) {
  const owners = new Set()
  const seen = new Set()
  const exported = new Set(items.map(item => item.symbol.id))
  const pending = []
  const suffix = /(?:Options|Input|Config|Limits)$/
  for (const { symbol, type, name, methods } of items) {
    if (suffix.test(name) || suffix.test(symbol.name)) {
      owners.add(symbol.id)
      pending.push(type)
    }
    for (const callable of [symbol, ...methods]) pending.push(...argumentsOf(checker, callable))
  }
  while (pending.length) {
    const type = pending.pop()
    if (!type || seen.has(type.id)) continue
    seen.add(type.id)
    for (const symbol of [type.getAliasSymbol(), type.getSymbol()]) {
      if (symbol) owners.add(symbol.id)
    }
    pending.push(...inputChildren(checker, type, exported))
  }
  return owners
}

function inventory(project, entries) {
  const all = entries.flatMap(entry => inspect(project, entry))
  const items = all.filter(item => typeof item !== 'string')
  const params = inputs(project.checker, items)
  const names = new Set(all.filter(item => typeof item === 'string'))
  for (const { key, symbol, members, methods } of items) {
    names.add(key)
    const fields = params.has(symbol.id) ? [...members, ...methods] : methods
    for (const field of fields) names.add(key + '.' + field.name.replace(/^__@(.+)@\d+$/, '$1'))
  }
  return [...names].sort()
}

export function declarations() {
  const api = new API()
  try {
    const config = resolve('scripts/rust-parity/tsconfig.json')
    const project = api.updateSnapshot({ openProjects: [config] }).getProject(config)
    return inventory(project, [...entries('packages'), ...entries('rust/npm')])
  } finally {
    api.close()
  }
}
