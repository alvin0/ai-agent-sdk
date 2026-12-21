import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'
import { BlockAssembler, type StreamChunk } from '../../packages/core/src/stream/index.ts'
import type { ContentBlock, DocumentBlock, ImageBlock } from '../../packages/core/src/message/content.ts'
import type { Message } from '../../packages/core/src/message/message.ts'
import * as messages from '../../packages/core/src/message/projection.ts'
import { isJsonValue } from '../../packages/core/src/primitives/json.ts'
import { snapshotJsonValue, type JsonSnapshotLimits } from '../../packages/core/src/primitives/json-snapshot.ts'
import { utf8ByteLength } from '../../packages/core/src/primitives/utf8.ts'
import { ModelError } from '../../packages/core/src/errors/model-error.ts'
import { errorChain, isContextWindowExceededError, isQuotaExceededError } from '../../packages/core/src/errors/agent-sdk-error.ts'
import { diagnosticErrorCode } from '../../packages/core/src/errors/diagnostic-code.ts'
import { normalizeModelFailure } from '../../packages/core/src/errors/failure.ts'
import { beginCoreCapabilityOperation, type CoreCapabilityFamily, type CoreCapabilityOperationName } from '../../packages/core/src/platform/capability-operation.ts'
import { bindRuntimeLoggerPlatform } from '../../packages/core/src/platform/logger-platform.ts'
import type { RuntimePlatform } from '../../packages/core/src/platform/adapter.ts'
import { timeoutValue } from '../../packages/core/src/platform/config.ts'
import type { SdkLogger } from '../../packages/core/src/logging/types.ts'
import { BusQueue } from '../../packages/core/src/observability/bus-queue.ts'
import type { BusOptions, QueueEntry } from '../../packages/core/src/observability/bus-types.ts'
import { validateBatchResult } from '../../packages/core/src/embedding/validation.ts'
import type { EmbeddingBatchRequest } from '../../packages/core/src/embedding/request.ts'
import type { EmbeddingVector } from '../../packages/core/src/embedding/result.ts'
import { EmbeddingError } from '../../packages/core/src/embedding/errors.ts'

import { snapshotObservationSpan } from '../../packages/core/src/observation/port.ts'
import { safeErrorRecord } from '../../packages/core/src/observation/event.ts'
import { busOptions } from '../../packages/core/src/internal/rust-host/bus-config.ts'
import type { ObservabilityOptions } from '../../packages/core/src/observability/types.ts'

import { DrainBackoff } from '../../packages/core/src/primitives/background-drain.ts'
import { IdleTimer } from '../../packages/core/src/stream/idle-timer.ts'
import { detachedFrozen } from '../../packages/core/src/primitives/snapshot.ts'

function fixture<T>(path: string): T {
  return JSON.parse(readFileSync(new URL(`../fixtures/parity/${path}.json`, import.meta.url), 'utf8')) as T
}

type Case = { operation: string; input: never; value?: unknown; error?: { name: string; message: string } }
type Invoker = (input: never) => unknown

function replay(area: string, operations: Record<string, Invoker>): void {
  describe(`Core leaf ${area} TypeScript recordings`, () => {
    fixture<Case[]>(`${area}/leaf`).forEach(({ operation, input, error, value }, index) => {
      it(`${index + 1}. ${operation}`, () => {
        const invoke = operations[operation]!
        if (error === undefined) expect(invoke(input)).toEqual(value)
        else expect(() => invoke(input)).toThrow(expect.objectContaining(error))
      })
    })
  })
}

replay('primitives', {
  isJsonValue,
  detach: detachedFrozen,
  drainBackoff: (commands: [string, number][]) => {
    let now = 0
    const backoff = new DrainBackoff(() => now)
    return commands.map(([action, time]) => {
      now = time
      if (action === 'fail') backoff.fail()
      if (action === 'succeed') backoff.succeed()
      return { failures: backoff.failures, paused: backoff.paused, resumesAt: backoff.resumesAt ?? null }
    })
  },
  utf8Bytes: (words: number[]) => utf8ByteLength(String.fromCharCode(...words)),
  jsonSnapshot: ({ value, limits }: { value: unknown; limits: JsonSnapshotLimits }) => snapshotJsonValue(value, limits),
})
replay('errors', {
  contextOverflow: isContextWindowExceededError,
  quotaExceeded: isQuotaExceededError,
  modelFailure: normalizeModelFailure,
  errorChain,
  diagnosticCode: diagnosticErrorCode,
  modelError: ({ message, code, ...options }: { message: string; code: string; status?: number }) =>
    new ModelError(message, code, options).failure,
})
replay('message', {
  imagePlaceholder: (block: ImageBlock) => messages.textOnlyImageText(block),
  documentPlaceholder: (block: DocumentBlock) => messages.textOnlyDocumentText(block),
  hasImage: (blocks: ContentBlock[]) => messages.contentHasImage(blocks),
  hasDocument: (blocks: ContentBlock[]) => messages.contentHasDocument(blocks),
  projectImages: (input: Message[]) => messages.projectImagesForTextModel(input),
  projectDocuments: (input: Message[]) => messages.projectDocumentsForTextModel(input),
})
replay('platform', {
  timeout: ({ value, allowZero }: { value: number; allowZero: boolean }) => timeoutValue(value, allowZero),
  capability: ({ family, name, ids, ticks, status, code }: {
    family: CoreCapabilityFamily; name: CoreCapabilityOperationName; ids: string[]; ticks: number[]
    status: 'success' | 'aborted' | 'error'; code: string
  }) => {
    const logs: unknown[] = []
    const logger = Object.fromEntries(['info', 'error'].map(level => [
      level, (message: string, fields: unknown) => logs.push({ level, message, fields }),
    ])) as unknown as SdkLogger
    const id = ids.values(), tick = ticks.values()
    bindRuntimeLoggerPlatform(logger, {
      randomHex: () => id.next().value!, monotonicNow: () => tick.next().value!,
      wallNow: () => 0, controller: () => new AbortController(), after: () => () => {},
    } satisfies RuntimePlatform)
    const operation = beginCoreCapabilityOperation(logger, family, name)
    if (status === 'success') operation.success()
    if (status === 'error') operation.fail({ code })
    if (status === 'aborted') operation.abort()
    operation.success()
    return logs
  },
})
replay('stream', {
  idleTimer: (commands: [string, number][]) => {
    let now = 0, count = 0, delay: number | undefined, pending: (() => void) | undefined
    const schedule = vi.spyOn(globalThis, 'setTimeout').mockImplementation((callback, ms) => {
      pending = callback
      delay = ms
      return 1 as unknown as ReturnType<typeof setTimeout>
    })
    const clear = vi.spyOn(globalThis, 'clearTimeout').mockImplementation(() => {
      pending = delay = undefined
    })
    try {
      const timer = new IdleTimer(100, () => { count++ }, () => now)
      return commands.map(([action, time]) => {
        now = time
        if (action === 'fire') {
          const fire = pending
          pending = delay = undefined
          fire?.()
        } else timer[action as 'arm' | 'stop' | 'dispose']()
        return [count, delay ?? null]
      })
    } finally { schedule.mockRestore(); clear.mockRestore() }
  },
  assemble: (chunks: StreamChunk[]) => {
    const assembler = new BlockAssembler()
    for (const chunk of chunks) assembler.push(chunk)
    return { blocks: assembler.blocks(), interrupted: assembler.interruptedBlocks(), replay: assembler.replayState,
      finish: assembler.finish, hasToolCalls: assembler.hasToolCalls, textBlocks: assembler.textBlocks() }
  },
})

replay('observation', {
  safeError: safeErrorRecord,
  spanSnapshot: ({ endMissing, ...input }: { endMissing?: boolean }) => {
    const span = snapshotObservationSpan(endMissing ? input : { ...input, end() {} })
    return span === undefined ? null : { correlation: span.correlation, traceparent: span.traceparent }
  },
})
fixture<Case[]>('observation/bus-options').forEach(({ input, error, value }, index) => {
  it(`replays observation options ${index + 1}`, () => {
    const run = () => busOptions(input as ObservabilityOptions)
    if (error === undefined) expect(run()).toEqual(value)
    else expect(run).toThrow(expect.objectContaining(error))
  })
})

it('replays the observation queue ordering and pacing recording', () => {
  const { limits, definitions, value } = fixture<{
    limits: BusOptions
    definitions: { id: string; priority: string; pending: string[]; bytes: number }[]
    value: unknown
  }>('observation/queue')
  const queue = new BusQueue(limits)
  const entries = definitions.map(({ id, priority, pending, bytes }) => ({
    event: { eventId: id, priority, sequence: 1, correlation: { runId: 'recording' } },
    pending: new Set(pending), bytes, protected: false,
  } as QueueEntry))
  try {
    for (const entry of entries) queue.add(entry)
    expect({
      bytes: queue.bytes, ids: [...queue.ids()], latest: entries.indexOf(queue.get('dup')!),
      evict: entries.indexOf(queue.admission(30) as QueueEntry),
      step: [...queue.stepIds(1, new Set(['one', 'two']))],
      batch: queue.select('batch', queue.ids(), 'one').map(entry => entries.indexOf(entry)),
      settled: queue.settle(entries[0]!, 'one'), backlog: queue.backlog('one'), deleted: queue.delete(entries[2]!),
      latestAfterDelete: queue.get('dup') ?? null,
    }).toEqual(value)
  } finally { queue.close() }
})

describe('Core leaf embedding result recordings', () => {
  const { batch, cases } = fixture<{
    batch: EmbeddingBatchRequest
    cases: { vectors: EmbeddingVector[]; error: object | null }[]
  }>('embedding/validation')
  cases.forEach(({ vectors, error }, index) => {
    it(`result ${index + 1}`, () => {
      if (error === null) return expect(() => validateBatchResult(batch, { vectors })).not.toThrow()
      try { validateBatchResult(batch, { vectors }) }
      catch (caught) {
        expect(caught).toBeInstanceOf(EmbeddingError)
        expect(caught).toMatchObject(error)
        return
      }
      throw new Error('Expected embedding validation to reject the recording')
    })
  })
})
