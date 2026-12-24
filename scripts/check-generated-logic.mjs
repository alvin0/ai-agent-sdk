// Generated TypeScript must not hide SDK decisions. Every generated source file
// that branches, compares or fills in a default needs a reviewed entry with its
// reason. The entry holds a digest of that logic, so a change of a condition,
// a default or a result needs a new review even when the number of branches
// stays the same.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { dirname, resolve } from 'node:path'
import parser from './eslint-tooling/parser.mjs'
import { REVIEWED } from './generated-logic-reviewed.mjs'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
// A branch counts with its body, because the body holds the result of the decision.
const WHOLE = new Set(['IfStatement', 'SwitchStatement', 'ConditionalExpression', 'LogicalExpression',
  'ThrowStatement', 'CatchClause'])
const LOOPS = new Set(['ForStatement', 'ForOfStatement', 'ForInStatement', 'WhileStatement', 'DoWhileStatement'])
const COMPARISONS = new Set(['===', '!==', '==', '!=', '<', '<=', '>', '>=', 'in', 'instanceof'])
const EMPTY = new Set(['{}', '[]', 'undefined'])

/** The parts of a node that decide something. The rest of the node is walked as well. */
function logic(node) {
  if (WHOLE.has(node.type)) return [node]
  if (LOOPS.has(node.type)) return [node.init, node.test, node.update, node.left, node.right].filter(Boolean)
  if (node.type === 'BinaryExpression') return COMPARISONS.has(node.operator) ? [node] : []
  if (node.type === 'AssignmentPattern') return [node.right]
  return node.type === 'CallExpression' && node.callee.object?.name === 'Math' ? [node] : []
}

function children(node) {
  return Object.entries(node).filter(([key]) => key !== 'parent').map(([, child]) => child)
}

function collect(node, text, found) {
  if (Array.isArray(node)) return node.forEach(child => collect(child, text, found))
  if (node === null || typeof node !== 'object' || typeof node.type !== 'string') return
  const parts = logic(node).map(part => text.slice(...part.range).replace(/\s+/g, ' '))
  const omitted = node.type === 'AssignmentPattern' && EMPTY.has(parts[0])
  if (parts.length > 0 && !omitted) found.push([node.type, ...parts].join(' '))
  collect(children(node), text, found)
}

function review(file) {
  const text = readFileSync(resolve(root, file), 'utf8').replaceAll('\r\n', '\n')
  const found = []
  collect(parser.parse(text, { sourceType: 'module', range: true }).body, text, found)
  const digest = createHash('sha256').update(found.join('\n')).digest('hex').slice(0, 12)
  return { found, digest }
}

const search = ['grep', '-l', '--untracked', '@generated', '--', 'packages/*/src/*.ts', 'packages/*/src/*.mjs']
const files = execFileSync('git', search, { cwd: root, encoding: 'utf8' }).trim().split('\n')
  .filter(file => !file.endsWith('.d.ts')).sort()
const reviews = new Map(files.map(file => [file, review(file)]).filter(([, { found }]) => found.length > 0))
if (process.argv.includes('--list')) {
  const only = process.argv[process.argv.indexOf('--list') + 1]
  for (const [file, { found, digest }] of reviews) {
    if (only === undefined) console.log(digest + '\t' + found.length + '\t' + file)
    else if (file === only) console.log([digest, ...found].join('\n'))
  }
  process.exit(0)
}
const errors = []
for (const [file, { found, digest }] of reviews) {
  const entry = REVIEWED[file]
  if (!entry) errors.push(`${file}: ${found.length} pieces of logic without a review. Move the decision to Rust.`)
  else if (digest !== entry[0]) errors.push(`${file}: the logic changed. It is now ${digest}, reviewed as ${entry[0]}.`)
}
for (const [file, [, reason]] of Object.entries(REVIEWED)) {
  if (!reviews.has(file)) errors.push(`${file}: no logic left. Remove the entry.`)
  if (!reason) errors.push(`${file}: missing reason`)
}
if (errors.length > 0) {
  console.error('Generated logic check failed. List the logic with --list <file>.\n' + errors.join('\n'))
  process.exit(1)
}
console.log(`Generated logic: ${reviews.size} reviewed of ${files.length} generated files`)
