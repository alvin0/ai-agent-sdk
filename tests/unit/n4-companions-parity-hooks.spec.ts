import recording from '../fixtures/parity/hooks-node/n4-command.json' with { type: 'json' }
import type { HookInput } from '@alvin0/ai-agent-sdk-core/agent'
import { expect, it } from 'vitest'
import { commandHook, type CommandHookOptions } from '../../packages/hooks-node/src/command.ts'
import { HookHandlerError } from '../../packages/hooks-node/src/protocol.ts'

const cases = [
  { name: 'plain', script: "process.stdout.write('command context')", limit: 100 },
  { name: 'ignored stdin', script: "process.stdout.write('ready'); process.exit(0)", limit: 100 },
  { name: 'failed exit', script: "process.stderr.write('reason'); process.exit(1)", limit: 100 },
  { name: 'overflow', script: "process.stdout.write('too long')", limit: 3 },
  { name: 'blocked with truncated UTF-8', script: "process.stderr.write('noé'); process.exit(2)", limit: 3 },
  { name: 'aborted', script: "setInterval(() => {}, 1000)", limit: 100 },
  { name: 'deadline', script: "setInterval(() => {}, 1000)", limit: 100, timeout: 50 },
]

it.each(cases)('replays command hook $name', async ({ name, script, limit, timeout }) => {
  const controller = new AbortController()
  const cause = { source: 'fixture' }
  const event = name === 'blocked with truncated UTF-8' ? 'PreToolUse' : 'SessionStart'
  const options: CommandHookOptions = {
    command: process.execPath, args: ['-e', script], maxOutputBytes: limit, timeoutMs: timeout ?? 1500,
  }
  const handler = commandHook(options)
  if (name === 'aborted') controller.abort(cause)
  const input = { hookEventName: event, sessionId: 'command-replay', signal: controller.signal } as unknown as HookInput
  const outcome = await Promise.resolve(handler(input)).then(
    value => ({ value: value ?? null }),
    (error: unknown) => {
      expect(error).toBeInstanceOf(HookHandlerError)
      const fault = error as HookHandlerError
      if (name === 'aborted') expect(fault.cause).toBe(cause)
      return { error: { name: fault.name, message: fault.message } }
    },
  )
  expect({ name, outcome }).toEqual(recording.find(row => row.name === name))
})
