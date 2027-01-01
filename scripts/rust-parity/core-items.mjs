// Index declarations reachable without the JS binding. Other optional SDK features may be enabled.
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

function combine(op, values) {
  if (op === 'not') return values[0] === undefined ? undefined : !values[0]
  if (op !== 'any' && op !== 'all') return undefined
  const short = op === 'any'
  if (values.includes(short)) return short
  return values.includes(undefined) ? undefined : !short
}

function predicate(tokens, binding) {
  const key = tokens.shift()
  if (tokens[0] === '=') {
    tokens.shift()
    const value = tokens.shift()
    return key === 'feature' && value === '"js-glue"' ? binding : undefined
  }
  if (tokens[0] !== '(') return key === 'test' ? false : undefined
  tokens.shift()
  const values = []
  while (tokens.length && tokens[0] !== ')') values.push(predicate(tokens, binding))
  tokens.shift()
  return combine(key, values)
}

function unavailable(attribute, binding) {
  if (!attribute.includes('cfg')) return true
  const args = attribute.slice(attribute.indexOf('(') + 1)
  return predicate(args.match(/"[^"]*"|\w+|[()=]/g) ?? [], binding) === false
}

// Skip strings and comments before looking for item names or the braces of a gated impl or module.
const lex = new RegExp([
  String.raw`//[^\n]*|/\*[^]*?\*/|r(#+)"[^]*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'`,
  String.raw`(#!?\s*\[\s*(?:cfg\s*\([^\]]*|(?:\w+::)?test\s*)\])|([{};])`,
  String.raw`\b(?:pub\s+)?use\s+[^;]+(?=;)|\bimpl(?:<[^;{}]+?>)?\s+\w+`,
  String.raw`\b(fn|struct|enum|trait|type|static|const(?!\s+fn\b)|mod)\s+(\w+)`,
  String.raw`\b(\w+)`,
].join('|'), 'g')

function blocked(scope, gated) {
  return gated || scope.at(-1)
}

function boundary(scope, mark, gated) {
  if (mark === '{') scope.push(blocked(scope, gated))
  if (mark === '}') scope.pop()
}

function index(file, used = new Set(), binding = false) {
  const scope = [false]
  const items = new Set()
  let gated = false
  for (const [token, , attr, mark, kind, name, word] of readFileSync(file, 'utf8').matchAll(lex)) {
    if (attr) {
      gated ||= unavailable(attr, binding)
      if (gated && attr.startsWith('#!')) return new Set()
    } else if (mark) {
      boundary(scope, mark, gated)
      gated = false
    } else if (!blocked(scope, gated)) {
      if (name) items.add(kind === 'mod' ? 'mod ' + name : name)
      if (word) used.add(word)
      // A public re-export from the Rust SDK exposes the core function directly to applications.
      if (file.includes('/host/src/') && /^pub\s+use\b/.test(token)) {
        for (const exported of token.match(/\b\w+\b/g)) used.add(exported)
      }
    }
  }
  return items
}

const declarations = new Map()

function visible(file, symbol) {
  if (!declarations.has(file)) declarations.set(file, index(file))
  return declarations.get(file).has(symbol)
}

export function sharedItem(root, file, symbol) {
  const parts = file.slice(root.length + 1, -3).split('/')
  if (['lib', 'mod'].includes(parts.at(-1))) parts.pop()
  if (!visible(file, symbol)) return false
  while (parts.length) {
    const name = parts.pop()
    const path = join(root, ...parts)
    const outer = parts.length ? path + '.rs' : join(root, 'lib.rs')
    const parent = existsSync(outer) ? outer : join(path, 'mod.rs')
    if (!existsSync(parent) || !visible(parent, 'mod ' + name)) return false
  }
  const { binding, standalone } = references(root)
  return !binding.has(symbol) || standalone.has(symbol)
}

// Only visit modules reachable in the corresponding build. Keeping the two passes separate
// lets a real call in the defining file count, but never the declaration, an impl or a test.
const uses = new Map()

function collect(file, directory, used, binding, visited = new Set()) {
  if (visited.has(file) || !existsSync(file)) return
  visited.add(file)
  const items = index(file, used, binding)
  if (!binding) declarations.set(file, items)
  for (const item of items) {
    if (!item.startsWith('mod ')) continue
    const path = join(directory, item.slice(4))
    const child = existsSync(path + '.rs') ? path + '.rs' : join(path, 'mod.rs')
    collect(child, path, used, binding, visited)
  }
}

function references(root) {
  if (uses.has(root)) return uses.get(root)
  const standalone = new Set()
  const binding = new Set()
  const host = join(root, '../../host/src')
  const glue = join(root, 'js_glue')
  collect(join(root, 'lib.rs'), root, standalone, false)
  collect(join(host, 'lib.rs'), host, standalone, false)
  collect(existsSync(glue + '.rs') ? glue + '.rs' : join(glue, 'mod.rs'), glue, binding, true)
  const result = { standalone, binding }
  uses.set(root, result)
  return result
}
