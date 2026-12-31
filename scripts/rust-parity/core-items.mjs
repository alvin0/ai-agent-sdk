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

function predicate(tokens) {
  const key = tokens.shift()
  if (tokens[0] === '=') {
    tokens.shift()
    const value = tokens.shift()
    return key === 'feature' && value === '"js-glue"' ? false : undefined
  }
  if (tokens[0] !== '(') return key === 'test' ? false : undefined
  tokens.shift()
  const values = []
  while (tokens.length && tokens[0] !== ')') values.push(predicate(tokens))
  tokens.shift()
  return combine(key, values)
}

function unavailable(attribute) {
  const args = attribute.slice(attribute.indexOf('(') + 1)
  return predicate(args.match(/"[^"]*"|\w+|[()=]/g) ?? []) === false
}

// Skip strings and comments before looking for item names or the braces of a gated impl or module.
const lex = new RegExp([
  String.raw`//[^\n]*|/\*[^]*?\*/|r(#+)"[^]*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'`,
  String.raw`(#!?\s*\[\s*cfg\s*\([^\]]*\])|([{};])`,
  String.raw`\b(fn|struct|enum|trait|type|static|const(?!\s+fn\b)|mod)\s+(\w+)`,
].join('|'), 'g')

function blocked(scope, gated) {
  return gated || scope.at(-1)
}

function boundary(scope, mark, gated) {
  if (mark === '{') scope.push(blocked(scope, gated))
  if (mark === '}') scope.pop()
}

function index(file) {
  const scope = [false]
  const items = new Set()
  let gated = false
  for (const [, , attr, mark, kind, name] of readFileSync(file, 'utf8').matchAll(lex)) {
    if (attr) {
      gated ||= unavailable(attr)
      if (gated && attr.startsWith('#!')) return new Set()
    } else if (mark) {
      boundary(scope, mark, gated)
      gated = false
    } else if (name && !blocked(scope, gated)) {
      items.add(kind === 'mod' ? 'mod ' + name : name)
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
  return true
}
