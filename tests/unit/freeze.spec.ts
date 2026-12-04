import { describe, expect, it } from 'vitest'
import { deepFreeze } from '../../packages/core/src/primitives/freeze.ts'
import { snapshotJsonObject } from '../../packages/core/src/primitives/json-snapshot.ts'

describe('deepFreeze', () => {
  it('freezes each child before reading its next sibling and preserves live abort signals', () => {
    const controller = new AbortController()
    const reads: string[] = []
    const child = {
      get value(): object {
        reads.push(Object.isFrozen(child) ? 'frozen child' : 'mutable child')
        return parent
      },
    }
    const parent = {
      get first() {
        reads.push(Object.isFrozen(parent) ? 'frozen parent' : 'mutable parent')
        return child
      },
      get second() {
        reads.push('second')
        return controller.signal
      },
    }

    expect(deepFreeze(parent)).toBe(parent)
    expect(reads).toEqual(['frozen parent', 'frozen child', 'second'])
    controller.abort('after freeze')
    expect(controller.signal.reason).toBe('after freeze')
  })

  it('propagates the original thrown accessor value before touching later properties', () => {
    const failure = { failed: true }
    const sibling = {}
    const parent = {
      first: { get value() { throw failure } },
      second: sibling,
    }

    let thrown: unknown
    try { deepFreeze(parent) }
    catch (error) { thrown = error }
    expect(thrown).toBe(failure)
    expect(Object.isFrozen(parent.first)).toBe(true)
    expect(Object.isFrozen(sibling)).toBe(false)
  })
})

describe('snapshotJsonObject', () => {
  it('keeps each cloned container frozen and detached from the input', () => {
    const page = { name: 'guide' }
    const snapshot = snapshotJsonObject({ pages: [page] }, {
      maxObjectFields: 8, maxArrayItems: 8, maxDepth: 8, maxNodes: 16, maxKeyBytes: 64, maxBytes: 512,
    })
    const pages = snapshot['pages'] as readonly unknown[]

    page.name = 'changed'
    expect(snapshot).toEqual({ pages: [{ name: 'guide' }] })
    expect(Object.isFrozen(snapshot)).toBe(true)
    expect(Object.isFrozen(pages)).toBe(true)
    expect(Object.isFrozen(pages[0])).toBe(true)
  })
})
