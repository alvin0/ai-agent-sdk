import { expect, it } from 'vitest'
import { messageDelivery } from '../../packages/core/src/agent/team/team-message.ts'
import type { SendAgentMessageRequest } from '../../packages/core/src/agent/team/types.ts'
import type { AddressableMember, LocalMemberRuntime } from '../../packages/core/src/agent/team/team-runtime-types.ts'
import fixtures from '../fixtures/parity/team/delegation.json'

it.each(fixtures)('replays the TypeScript delivery policy for $inputs', ({ inputs, expected }) => {
  const sender = { kind: 'local', name: 'sender' } as LocalMemberRuntime
  const target = inputs.same ? sender : { kind: inputs.kind, name: inputs.name } as AddressableMember
  const request = { delivery: inputs.delivery } as unknown as SendAgentMessageRequest
  try {
    expect(messageDelivery(sender, target, request)).toBe(expected)
  } catch (error) {
    expect({ name: (error as Error).name, message: (error as Error).message }).toEqual(expected)
  }
})
