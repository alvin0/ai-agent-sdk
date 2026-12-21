import { expect, it } from 'vitest'
import * as metadata from '../../packages/core/src/agent/history/event-metadata.ts'
import { encodeToolPairing } from '../../packages/core/src/agent/history/normalize-metadata.ts'
import { selectMeasuredCompactablePrefix } from '../../packages/core/src/agent/memory/compaction-prefix.ts'
import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import type { Message } from '../../packages/core/src/message/index.ts'
import events from '../fixtures/parity/history/event-metadata-glue.json'
import pairing from '../fixtures/parity/history/tool-pairing-glue.json'

it.each(events)('replays history metadata through $method', row => {
  const method = metadata[row.method as keyof typeof metadata] as (...args: unknown[]) => void
  const run = () => method(...row.args, requireRustRuntime())
  if (row.error === undefined) expect(run).not.toThrow()
  else expect(run).toThrow(expect.objectContaining(row.error))
})

it.each(pairing)('replays message tool pairing and compaction selection', row => {
  const messages = row.input as unknown as Message[]
  const surface = messages.map((message, index) => ({ seq: index + 1, message }))
  expect(encodeToolPairing(messages)).toEqual(row.pairing)
  expect([1, 15, 99].map(retain =>
    selectMeasuredCompactablePrefix(surface, retain).map(node => node.seq))).toEqual(row.prefixes)
})
