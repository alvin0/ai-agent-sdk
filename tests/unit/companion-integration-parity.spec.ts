import { expect, it, vi } from 'vitest'
import cases from '../fixtures/parity/companion-integration/operations.json'
import * as a2a from '../../packages/a2a/src/common/integration-operation.ts'
import * as client from '../../packages/mcp/src/common/integration-operation.ts'
import * as server from '../../packages/mcp-server/src/common/integration-operation.ts'
import { RecordingLogger } from './fixtures/integration-logger.ts'

const profiles = {
  'mcp-client': [client.beginIntegrationOperation, client.integrationErrorCode],
  'mcp-server': [server.beginIntegrationOperation, server.integrationErrorCode],
  a2a: [a2a.beginA2AIntegrationOperation, a2a.a2aErrorCode],
} as const

it.each(cases)('replays TypeScript $profile operation $status', fixture => {
  const [start, errorCode] = profiles[fixture.profile as keyof typeof profiles]
  let ids = 0
  let elapsed = 0
  const uuid = vi.spyOn(crypto, 'randomUUID').mockImplementation(
    () => `recorded-${++ids}` as ReturnType<typeof crypto.randomUUID>,
  )
  const clock = vi.spyOn(performance, 'now').mockImplementation(() => elapsed += 4)
  try {
    const logger = new RecordingLogger()
    const operation = start(logger, fixture.family as never, fixture.operation as never)
    expect(() => operation.attempt(0)).toThrow(expect.objectContaining(fixture.invalid))
    const attempt = operation.attempt(1)
    for (const target of [attempt, operation]) {
      if (fixture.status === 'error') target.fail(fixture.code)
      else if (fixture.status === 'aborted') target.abort()
      else target.success()
    }
    attempt.fail('ignored')
    operation.abort()
    expect(logger.entries).toEqual(fixture.records)
    for (const [code, expected] of fixture.errorCodes) {
      expect(errorCode(code === null ? null : { code })).toBe(expected)
    }
  } finally {
    uuid.mockRestore()
    clock.mockRestore()
  }
})
