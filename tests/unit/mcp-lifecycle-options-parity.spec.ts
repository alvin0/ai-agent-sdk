import { expect, it } from 'vitest'
import { mcpDispatch } from '../../packages/mcp/src/internal/rust-runtime/index.ts'
import { runMcpTask, type McpCallback } from '../../packages/mcp/src/internal/effects.ts'
import oauthCases from '../fixtures/parity/mcp/oauth-completion.json'
import cases from '../fixtures/parity/mcp/lifecycle-options.json'

it.each(cases)('replays TypeScript MCP lifecycle policy for $operation $input', ({ operation, input, expected }) => {
  const invoke = () => mcpDispatch(operation, input)
  if ('error' in expected) expect(invoke).toThrow(expect.objectContaining(expected.error))
  else expect(invoke()).toEqual(expected.ok)
})

it.each(oauthCases)('replays OAuth callback completion with exchange failure=$fail', async ({ fail, trace, error }) => {
  const visited: string[] = []
  const failure = new Error(error ?? undefined)
  const callbacks = new Map<string, McpCallback>(trace.map(name => [name, () => {
    visited.push(name)
    if (fail && name === 'exchangeAuthorization') throw failure
  }]))
  const final = runMcpTask('finishOAuth', {}, callbacks)
  if (fail) await expect(final).rejects.toBe(failure)
  else await expect(final).resolves.toBeNull()
  expect(visited).toEqual(trace)
})
