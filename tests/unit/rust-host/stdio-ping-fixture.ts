import { createInterface } from 'node:readline'

const lines = createInterface({ input: process.stdin, crlfDelay: Infinity })
const replies: unknown[] = []
const catalog = { tools: [{ name: 'echo', description: 'Answer', inputSchema: { type: 'object' } }] }
function send(message: object) {
  process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...message }) + '\r\n')
}
for await (const line of lines) {
  const message = JSON.parse(line)

  if (!message.method) {
    replies.push(message)
    if (message.id === 'p') send({ id: 11, method: 'fixture/unknown' })
    if (message.id === 11) send({ id: 1, result: catalog })
    continue
  }
  if (message.method === 'notifications/cancelled') {
    replies.push(message)
    send({ id: message.params.requestId, result: { content: [] } })
    continue
  }
  if (message.id === 3 && process.argv[2] === 'cancel') continue
  if (message.id === 1 && process.argv[2] === 'ping') {
    send({ id: 'p', method: 'ping' })
    continue
  }
  if (message.id === 1 && process.argv[2] === 'stray') send({ id: 999, result: {} })
  if (message.method === 'initialize') {
    const serverInfo = { name: 'peer', version: '1' }
    send({ id: message.id, result: { protocolVersion: '2025-11-25', capabilities: { tools: {} }, serverInfo } })
    continue
  }
  if (message.method === 'notifications/initialized') continue
  const fields = message.method === 'tools/list'
    ? catalog
    : { content: [{ type: 'text', text: '🍎' }], structuredContent: { replies, id: message.id } }
  send({ id: message.id, result: fields })
}
