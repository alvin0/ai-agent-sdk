// Five durable rows from one offline agent turn. Reused by the timed loop,
// crossing counter and parity checks. Image references never trigger I/O.
export function mixedRows(turns = 2000) {
  return Array.from({ length: turns }, (_, i) => {
    const callId = 'call-' + i
    const args = JSON.stringify({ path: 'cache/' + i })
    const model = { kind: 'model', provider: 'benchmark', model: 'gpt-6-luna' }
    const image = { type: 'image', source: { kind: 'file', fileId: 'chart-' + i } }
    const text = { type: 'text', text: 'Cache hits increased by ' + (i % 30) + '%.' }
    const result = { isError: false, value: { hits: i }, content: [text], meta: { cached: true } }
    return [
      { kind: 'user', message: {
        id: 'u-' + i, role: 'user', source: { kind: 'user' },
        content: [{ type: 'text', text: 'Check the cache against this chart.' }, image],
      } },
      { kind: 'assistant', message: {
        id: 'a-' + i, role: 'assistant', source: model,
        content: [
          { type: 'reasoning', kind: 'summary', text: 'Read the matching report.' },
          { type: 'tool-call', id: callId, name: 'read', arguments: args },
        ],
      }, usage: { inputTokens: 25, outputTokens: 8 } },
      { kind: 'tool-call', callId, name: 'read', rawArguments: args },
      { kind: 'tool-result', callId, message: {
        id: 'r-' + i, role: 'user', source: { kind: 'tool', callId },
        content: [{ type: 'tool-result', toolCallId: callId, content: [text], isError: false }],
      }, result },
      { kind: 'assistant', message: {
        id: 'answer-' + i, role: 'assistant', source: model,
        content: [text], trace: { report: i },
      } },
    ]
  }).flat()
}
