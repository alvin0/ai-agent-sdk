import assert from 'node:assert/strict'
import { appendFileSync } from 'node:fs'
import { randomUUID } from 'node:crypto'
import { setTimeout } from 'node:timers/promises'
import { defineTool, ToolRegistry } from '@alvin0/ai-agent-sdk-core/agent'
import { createMcpServer, serveMcpStdio } from '@alvin0/ai-agent-sdk-mcp-node-server'

const receipts = new Map()
const record = row => appendFileSync(process.argv[2], JSON.stringify(row) + '\n')
const tools = new ToolRegistry()
function register(name, description, properties, execute) {
  tools.register(defineTool({
    name, description, execute,
    parameters: { type: 'object', properties, required: Object.keys(properties), additionalProperties: false },
  }))
}
const string = { type: 'string' }
const integer = { type: 'integer' }
register('price_order', 'Quote a synthetic warehouse order and return its receipt.', { sku: string, quantity: integer },
  ({ sku, quantity }) => {
    assert.equal(sku, 'test-dock')
    assert.equal(quantity, 3)
    const quoteTotal = 129 * quantity
    const receipt = randomUUID()
    receipts.set(receipt, quoteTotal)
    record({ tool: 'price_order', receipt })
    return { quoteTotal, receipt }
  })
register('attest_order', 'Verify the quote receipt from price_order and add shipping.', { receipt: string, quoteTotal: integer },
  ({ receipt, quoteTotal }) => {
    assert.equal(receipts.get(receipt), quoteTotal)
    const finalTotal = quoteTotal + 17
    const attestation = randomUUID()
    record({ tool: 'attest_order', receipt, finalTotal, attestation })
    return { finalTotal, attestation }
  })
register('hold_order', 'Hold a synthetic order to exercise cancellation.', { probe: string },
  async ({ probe }, { signal }) => {
    assert.equal(probe, 'cancel-probe')
    record({ tool: 'hold_order' })
    try {
      await setTimeout(6_000, undefined, { signal })
    } finally {
      record({ tool: signal.aborted ? 'hold_canceled' : 'hold_expired' })
    }
    return { held: true }
  })

serveMcpStdio(createMcpServer({ id: 'warehouse-fixture', tools }))
