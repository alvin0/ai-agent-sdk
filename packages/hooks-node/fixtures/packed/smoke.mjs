import assert from 'node:assert/strict'
import { commandHook } from '@alvin0/ai-agent-sdk-hooks-node'

const handler = commandHook({
  command: process.execPath,
  args: ['-e', 'process.stdout.write("packed hook context")'],
})
assert.deepEqual(await handler({
  hookEventName: 'SessionStart', source: 'startup', signal: new AbortController().signal,
}), { additionalContext: 'packed hook context' })
