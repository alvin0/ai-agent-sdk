function bytesOf(value) {
  return new TextEncoder().encode(JSON.stringify(value)).byteLength
}

/** The stored tool receipt duplicates payload bytes, but contributes one image to the window. */
export function assertImageRetention({ ToolCallId, createToolResultMessage }, { History }) {
  const image = { type: 'image', source: { kind: 'base64', mediaType: 'image/png', data: 'A'.repeat(1000) } }
  const context = { type: 'image', source: { kind: 'url', url: 'https://example.invalid/i' } }
  const replacement = { type: 'text', text: '[Dropped]' }
  const longReplacement = { type: 'text', text: 'P'.repeat(256) }
  const content = [image]
  const callId = ToolCallId('image-retention')
  const history = new History()
  history.append({ kind: 'tool-call', callId, name: 'capture', rawArguments: '{}' })
  history.append({
    kind: 'tool-result', callId, message: createToolResultMessage({ callId, content, isError: false }),
    result: { isError: false, value: 'captured', content, additionalContext: [context] },
  })
  const before = bytesOf(history.snapshot())
  const projected = []
  history.configureImageRetention({ keepLatest: 0, persist: 'drop-pruned', placeholder(info) {
    projected.push(info.sourceKind)
    return info.sourceKind === 'base64' ? replacement : longReplacement
  } })
  const current = history.snapshot()
  const metrics = history.imageRetentionSnapshot()
  const saved = 2 * (bytesOf(image) - bytesOf(replacement))
  const delta = saved + bytesOf(context) - bytesOf(longReplacement)
  if (metrics?.imagesRetained !== 0 || metrics.persistedImagesPruned !== 2
    || metrics.persistedBytesSaved !== saved || before - bytesOf(current) !== delta) {
    throw new Error('image retention changed receipt counting or byte accounting')
  }
  if (projected.at(-1) !== 'url' || JSON.stringify(current).includes(image.source.data)) {
    throw new Error('image retention changed projection order or leaked retired image bytes')
  }
  return true
}
