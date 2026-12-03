import { describe, expect, it } from 'vitest'
import { buildTraceTree, type AgentProcessSpan, type TraceEvent, type TraceRef } from '@alvin0/ai-agent-sdk-core/agent'

const at = '2026-01-01T00:00:00.000Z'

function trace(id: string, parentId: string | null = null): TraceRef {
  return { traceId: 'trace', spanId: id, parentSpanId: parentId } as TraceRef
}

function start(id: string, parentId: string | null = null, name = id): TraceEvent {
  return { type: 'span-start', trace: trace(id, parentId), name, kind: 'chat', at }
}

function end(id: string, value = at): TraceEvent {
  return { type: 'span-end', trace: trace(id), status: 'success', at: value }
}

function childNames(span: AgentProcessSpan): string[] {
  return span.children.map(child => child.name)
}

describe('trace arrival order', () => {
  it('keeps orphans, previous duplicates, and cyclic references in arrival order', () => {
    const tree = buildTraceTree([
      start('orphan', 'parent'),
      start('parent'),
      start('child', 'parent'),
      start('parent', null, 'replacement'),
      end('parent', '2026-01-01T00:00:00.010Z'),
      end('never-started'),
      start('self', 'self'),
      end('self'),
      start('cycle-a', 'cycle-b'),
      start('cycle-b', 'cycle-a'),
      start('late-child', 'parent'),
    ])
    expect(tree.map(span => [span.name, span.status, span.durationMs])).toEqual([
      ['orphan', 'unknown', null],
      ['parent', 'unknown', null],
      ['replacement', 'success', 10],
      ['cycle-a', 'unknown', null],
    ])
    expect(tree.map(childNames)).toEqual([
      [], ['child'], ['late-child'], ['cycle-b'],
    ])
  })

  it('keeps host payload identity within the clone while protecting input objects', () => {
    const payload = { content: ['synthetic'] }
    const first = { ...start('first'), input: payload } as TraceEvent
    const last = { ...end('first', 'invalid date'), output: payload } as TraceEvent
    const [span] = buildTraceTree([first, last])
    expect(span?.input).toBe(span?.output)
    expect(span?.input).not.toBe(payload)
    expect(span?.durationMs).toBeNull()
    expect(Object.isFrozen(span?.input)).toBe(true)
    expect(Object.isFrozen((span?.input as typeof payload).content)).toBe(true)
    expect(Object.isFrozen(payload)).toBe(false)
  })

  it('preserves lone surrogates and opaque identity for untyped event producers', () => {
    const opaque = {}
    const long = '飛行'.repeat(512)
    const untyped: TraceEvent = { ...start('unused'), trace: trace(opaque as unknown as string) }
    const tree = buildTraceTree([
      start('\ud800'), start('\ud801'), start('match', '\ud800'),
      start(''), start('\0#0'), untyped, start('opaque-child', opaque as unknown as string),
      start(long), start('long-id-child', long),
      end('\ud801'), end(''), end(long),
    ])
    expect(tree.map(span => [span.status, childNames(span)])).toEqual([
      ['unknown', ['match']], ['success', []], ['success', []], ['unknown', []], ['unknown', ['opaque-child']],
      ['success', ['long-id-child']],
    ])
  })

  it('skips unknown end getters and surfaces the original known end getter exception', () => {
    const failure = new Error('synthetic getter failure')
    const reads: string[] = []
    const unknown = Object.defineProperty(end('missing'), 'status', {
      get() { throw new Error('unexpected unknown status read') },
    })
    const known = Object.defineProperties(end('first'), {
      status: { get() { reads.push('status'); return 'success' } },
      at: { get() { reads.push('at'); throw failure } },
      output: { get() { reads.push('output') } },
    })
    let thrown: unknown
    try { buildTraceTree([start('first'), unknown, known]) } catch (error) { thrown = error }
    expect(thrown).toBe(failure)
    expect(reads).toEqual(['status', 'at'])
  })
})
