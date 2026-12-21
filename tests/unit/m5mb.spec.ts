import { expect, it } from 'vitest'
import { detachedFrozen, isDetachedPlainSnapshot } from '../../packages/core/src/primitives/snapshot.ts'
import { countImages, resolveImageRetention, retainLatestImagesInMessages } from '../../packages/core/src/agent/history/image-retention.ts'
import { captureEmbeddingItems } from '../../packages/core/src/composition/embedding/input-transport.ts'
import { validateResult } from '../../packages/core/src/embedding/result-transport.ts'
import { linkedMemory } from '../../packages/core/src/internal/rust-host/run-engine-memory.ts'
import { ToolError } from '../../packages/core/src/agent/tool/errors.ts'
import { scalar } from '../../packages/core/src/internal/rust-host/composition.ts'
import { syncAgentPolicy } from '../../packages/core/src/internal/rust-host/agent-policy.ts'
import { AgentSdkError } from '../../packages/core/src/errors/agent-sdk-error.ts'

function observe<T extends object>(name: string, target: T, reads: string[]): T {
  return new Proxy(target, {
    get(object, key, receiver) {
      reads.push(name + '.' + String(key))
      return Reflect.get(object, key, receiver)
    },
  })
}

it('detaches aliases once, including cycles, exact property keys and array length reads', () => {
  const reads: string[] = []
  const child = observe('child', { x: 1n, ['__proto__']: 42, ['\ud800']: 2 }, reads)
  const array = observe('list', [child], reads)
  const root = { array, child, self: undefined as unknown }
  const input = observe('root', root, reads)
  root.self = input
  const result = detachedFrozen(input)
  expect(reads).toEqual(['root.array', 'list.length', 'list.length', 'list.length', 'list.0',
    'child.x', 'child.__proto__', 'child.\ud800', 'list.length', 'root.child', 'root.self'])
  expect(result.self).toBe(result)
  expect(result.array[0]).toBe(result.child)
  expect(result.child.x).toBe(1n)
  expect(result.child['__proto__']).toBe(42)
  expect(result.child['\ud800']).toBe(2)
  expect(isDetachedPlainSnapshot(result.child)).toBe(true)
  expect(detachedFrozen(result)).toBe(result)
  expect(Object.isFrozen(result.array)).toBe(true)
})

it('restarts structured cloning at the first exotic child without publishing partial copies', () => {
  const reads: string[] = []
  const result = detachedFrozen({
    get first() { reads.push('first'); return new Date(123) },
    get last() { reads.push('last'); return 1 },
  })
  expect(reads).toEqual(['first', 'first', 'last'])
  expect(result.first.getTime()).toBe(123)
  expect(isDetachedPlainSnapshot(result)).toBe(false)
})

it('finishes the message before accessing result context and follows live block reads', () => {
  const reads: string[] = []
  const image = observe('leaf', { type: 'image' }, reads)
  const row = observe('row', { content: [image] }, reads)
  const result = observe('result', { additionalContext: [image] }, reads)
  expect(countImages(observe('event', { message: row, result }, reads))).toBe(2)
  expect(reads).toEqual(['event.type', 'event.content', 'event.message', 'event.message',
    'row.type', 'row.content', 'row.type', 'leaf.type', 'event.result',
    'result.additionalContext', 'result.additionalContext', 'leaf.type'])
  const block = observe('block', { type: 'text', text: 'unchanged' }, reads)
  const input = observe('message', { content: [block, { type: 'image', source: { kind: 'url', url: 'x' } }] }, reads)
  const policy = resolveImageRetention({ keepLatest: 0, placeholder: () => 'replaced' })!
  reads.length = 0
  retainLatestImagesInMessages([input] as never, policy)
  expect(reads).toEqual(['message.type', 'message.content', 'message.type', 'block.type', 'block.content',
    'message.content', 'block.type', 'block.type', 'block.type', 'message.content', 'message.content'])
})

it('closes nested image iterators inside out and keeps the getter exception', () => {
  const thrown = new Error('getter')
  const closed: string[] = []
  function layer(name: string, child: unknown) {
    return Object.assign([], { *[Symbol.iterator]() {
      try { yield child } finally { closed.push(name) }
    } })
  }
  const input = layer('outer', layer('inner', { get type() { throw thrown } }))
  expect.assertions(2)
  try { countImages(input) } catch (error) { expect(error).toBe(thrown) }
  expect(closed).toEqual(['inner', 'outer'])
})

it('retains the original part validation and projection reads and closes on failure', () => {
  const reads: string[] = []
  const part = observe('part', { type: 'text', text: 'ok' }, reads)
  expect(captureEmbeddingItems([[part]])[0]?.contentParts[0]?.text).toBe('ok')
  expect(reads).toEqual(['part.type', 'part.text', 'part.text'])
  const bad = Object.assign([], { *[Symbol.iterator]() {
    try { yield { type: 'text', text: 123 } } finally { reads.push('closed') }
  } })
  expect(() => captureEmbeddingItems(['ok', bad])).toThrow(expect.objectContaining({ itemIndexes: [1] }))
  expect(reads.at(-1)).toBe('closed')
})

it('reads the adapter result in count, index, values, width and truncation order', () => {
  const reads: string[] = []
  const item = observe('item', { index: 7 }, reads)
  const vector = observe('vector', { index: 7, values: [2], truncated: false }, reads)
  const batch = observe('batch', { items: [item], dimensions: 1, truncation: 'reject' }, reads)
  const result = observe('result', { vectors: [vector] }, reads)
  validateResult(batch as never, result as never)
  expect(reads).toEqual(['result.vectors', 'batch.items', 'batch.items', 'item.index', 'result.vectors',
    'vector.index', 'result.vectors', 'vector.values', 'vector.values', 'batch.dimensions',
    'result.vectors', 'vector.values', 'batch.truncation', 'result.vectors', 'vector.truncated'])
})

it('gives invalid vector prefixes precedence over later thrown accessors', () => {
  const thrown = new Error('index')
  const batch = { items: [{ index: 1 }, { index: 2 }] }
  const run = (index: number) => validateResult(batch as never, {
    vectors: [{ index }, { get index() { throw thrown } }],
  } as never)
  expect(() => run(9)).toThrow(/duplicate, missing or out-of-range/)
  expect.assertions(2)
  try { run(1) } catch (error) { expect(error).toBe(thrown) }
})

it('compares memory fields in order and retains the published item identity', () => {
  const reads: string[] = []
  const item = { id: 'id', kind: 'fact' as const, content: 'a', createdAt: '1', updatedAt: '2' }
  const prior = observe('prior', item, reads)
  const current = observe('current', { ...item }, reads)
  const detached = { snapshot: () => ({ items: [current] }) }
  const memory = linkedMemory({} as never, () => detached as never, undefined, [prior])
  reads.length = 0
  const rows = memory.items()
  expect(reads).toEqual(['current.id', 'prior.kind', 'current.kind', 'prior.content', 'current.content',
    'prior.createdAt', 'current.createdAt', 'prior.updatedAt', 'current.updatedAt', 'prior.id'])
  expect(rows[0]).toBe(prior)
  current.content = 'changed'
  expect(memory.items()[0]).toBe(current)
})

it('uses Rust error tags and preserves cause identity without inspecting host scalar properties', () => {
  const reads: string[] = []
  const cause = observe('value', {}, reads)
  expect(scalar(cause)).toEqual({ type: 'object' })
  expect(reads).toEqual([])
  const error = ToolError.respondToModel('message', undefined, observe('options', { cause }, reads))
  expect(error.cause).toBe(cause)
  expect(error.code).toBe('TOOL_FAILED')
  expect(reads).toEqual(['options.cause'])
  expect(ToolError.fatal('error', '').code).toBe('')
  expect(() => syncAgentPolicy(() => JSON.stringify({
    error: { name: 'AgentSdkError', message: 'message', code: 'ANY_CODE' },
  }), 'test', null)).toThrow(AgentSdkError)
})
