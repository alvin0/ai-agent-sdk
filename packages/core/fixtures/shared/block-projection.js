export function assertBlockProjection({ BlockAssembler, ToolCallId }) {
  const assembler = new BlockAssembler()
  const closedText = { type: 'text', text: '\ud83d' }
  const nativeTool = { type: 'native-tool-call', id: 'native', name: 'lookup', content: [] }
  const replayState = {
    response: { provider: 'fixture' },
    blocks: ['text', 'native', 'blank', 'tool', 'final'],
  }

  assembler.push({ type: 'block-end', index: 42, block: closedText })
  assembler.push({ type: 'text-delta', index: 42, text: 'ignored after close' })
  assembler.push({ type: 'block-end', index: 7, block: nativeTool })
  assembler.push({ type: 'text-delta', index: 12, text: '\ufeff\u00a0' })
  assembler.push({ type: 'tool-call-delta', index: 20, id: ToolCallId('tool'), name: 'lookup', argumentsDelta: '{' })
  assembler.push({ type: 'text-delta', index: 5, text: '\udc36' })
  assembler.push({ type: 'finish', reason: { kind: 'max-tokens' }, replayState })

  assertProjection(assembler.textBlocks(), [
    { index: 42, block: closedText, beforeNativeCall: true },
    { index: 12, block: { type: 'text', text: '\ufeff\u00a0' }, beforeNativeCall: false },
    { index: 5, block: { type: 'text', text: '\udc36' }, beforeNativeCall: false },
  ])
  assertProjection(assembler.interruptedBlocks(), [closedText, { type: 'text', text: '\udc36' }])
  assertProjection(assembler.blocks(), [closedText, nativeTool,
    { type: 'text', text: '\ufeff\u00a0' }, { type: 'text', text: '\udc36' },
  ])
  const replay = assembler.replayState
  assertProjection(replay, { response: replayState.response, blocks: ['text', 'native', 'blank', 'final'] })
  if (assembler.blocks()[0] !== closedText || replay.response !== replayState.response) {
    throw new Error('packed block projection lost payload identity')
  }
  for (const text of ['a\udc36', 'b\ud83d', '\udc36\ud83d', '\ud83d\udc36']) {
    const partial = new BlockAssembler()
    partial.push({ type: 'text-delta', index: 0, text })
    assertProjection(partial.blocks(), [{ type: 'text', text }])
  }
  assertAccessorOrder(BlockAssembler)
  assertReentrantInterruption(BlockAssembler)
  assertReentrantClose(BlockAssembler)
  assertReopenedClose(BlockAssembler)
  assertUncommittedClose(BlockAssembler)
}

function assertAccessorOrder(BlockAssembler) {
  const assembler = new BlockAssembler()
  const reads = []
  const first = { get type() { reads.push('first'); return 'text' }, text: 'a' }
  const middle = {
    get type() {
      reads.push('middle')
      return reads.length === 2 ? 'native-tool-call' : 'text'
    },
    text: 'b',
  }
  const last = { get type() { reads.push('last'); return 'text' }, text: 'c' }
  assembler.push({ type: 'block-end', index: 4, block: first })
  assembler.push({ type: 'block-end', index: 3, block: middle })
  assembler.push({ type: 'block-end', index: 2, block: last })
  reads.length = 0
  const positions = assembler.textBlocks().map(({ index, beforeNativeCall }) => [index, beforeNativeCall])
  assertProjection(positions, [[4, true], [3, false], [2, false]])
  assertProjection(reads, ['last', 'middle', 'first', 'first', 'middle', 'middle', 'last', 'last'])
}

function assertReentrantInterruption(BlockAssembler) {
  const assembler = new BlockAssembler()
  let reading = false
  const lateBlock = { get type() {
    if (reading) assembler.push({ type: 'text-delta', index: 2, text: 'extra' })
    return 'reasoning'
  }, text: 'explanation' }
  assembler.push({ type: 'text-delta', index: 2, text: 'original' })
  assembler.push({ type: 'block-end', index: 3, block: lateBlock })
  reading = true
  const prefix = assembler.interruptedBlocks()
  reading = false
  if (prefix[1] !== lateBlock || prefix[0]?.text !== 'original') {
    throw new Error('packed interruption changed a partial after capturing its prefix')
  }
}

function assertReentrantClose(BlockAssembler) {
  const assembler = new BlockAssembler()
  const outer = { type: 'text', text: '\ud800' }
  const nested = { type: 'text', text: 'nested' }
  let reads = 0
  assembler.push({
    type: 'block-end', index: NaN,
    get block() {
      if (++reads === 2) assembler.push({ type: 'block-end', index: NaN, block: nested })
      return outer
    },
  })
  assembler.push({
    type: 'text-delta', index: NaN,
    get text() { throw new Error('packed late delta read its text') },
  })
  let duplicateReads = 0
  assembler.push({
    type: 'block-end', index: NaN,
    get block() { duplicateReads++; return nested },
  })
  if (reads !== 2 || duplicateReads !== 1 || assembler.blocks()[0] !== outer) {
    throw new Error('packed reentrant close changed its getter order or authoritative block')
  }
}

function assertUncommittedClose(BlockAssembler) {
  const assembler = new BlockAssembler()
  const failure = new Error('scripted block getter failure')
  const partial = { type: 'text', text: 'not committed' }
  let reads = 0
  try {
    assembler.push({
      type: 'block-end', index: -0,
      get block() {
        if (++reads === 2) throw failure
        return partial
      },
    })
    throw new Error('packed close did not throw its payload error')
  } catch (error) {
    if (error !== failure) throw error
  }
  assembler.push({ type: 'text-delta', index: 0, text: '\udc00' })
  assertProjection(assembler.blocks(), [{ type: 'text', text: '\udc00' }])
  assembler.push({ type: 'block-end', index: 0, block: partial })
  if (assembler.blocks()[0] !== partial) throw new Error('packed close did not retry after the payload error')
}

function assertReopenedClose(BlockAssembler) {
  const assembler = new BlockAssembler()
  const nested = { type: 'text', text: 'nested' }
  assembler.push({ type: 'text-delta', index: 1, text: 'before' })
  let reads = 0
  assembler.push({
    type: 'block-end', index: 1,
    get block() {
      if (++reads === 1) return nested
      assembler.push({ type: 'block-end', index: 1, block: nested })
      return undefined
    },
  })
  assembler.push({ type: 'text-delta', index: 1, text: ' after' })
  assertProjection(assembler.blocks(), [{ type: 'text', text: 'before after' }])
  assembler.push({ type: 'block-end', index: 1, block: nested })
  if (assembler.blocks()[0] !== nested) throw new Error('packed reopened block did not accept its new close')
}

function assertProjection(actual, expected) {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    throw new Error(`packed block projection failed: ${JSON.stringify(actual)}`)
  }
}
