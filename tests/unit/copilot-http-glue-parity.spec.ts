import { AgentSdkError } from '@alvin0/ai-agent-sdk-core'
import { expect, it } from 'vitest'
import fixture from '../fixtures/parity/copilot/http-glue.json'
import {
  copilotFetch, copilotUrl, issuerOf, positiveSafeInteger, raceAbort, readCopilotResponseText,
} from '../../packages/provider-copilot/src/common/http.ts'

async function fault(work: () => unknown): Promise<{ name: string; code?: string; message: string }> {
  try { await work() } catch (error) {
    if (!(error instanceof Error)) throw error
    return {
      name: error instanceof AgentSdkError ? 'AgentSdkError' : error.name,
      ...(error instanceof AgentSdkError ? { code: error.code } : {}),
      message: error.message,
    }
  }
  throw new Error('Expected the fixture operation to reject')
}

it('replays the original Copilot HTTP pin, request, body limits, and cancellation', async () => {
  const pin = issuerOf('baseUrl', 'https://EXAMPLE.test/service///', 'https://fallback.test')
  expect(pin).toEqual(fixture.pin)
  expect(Object.isFrozen(pin)).toBe(true)
  const path = copilotUrl(pin, '/chat/completions')
  expect(path).toBe(fixture.path)
  expect(await fault(() => copilotUrl(pin, '//external.test/'))).toEqual(fixture.invalidPath)
  expect(await fault(() => issuerOf('baseUrl', 'http://example.test', 'https://fallback.test'))).toEqual(fixture.invalidIssuer)
  expect(await fault(() => positiveSafeInteger(Number.NaN, 'maxResponseBytes'))).toEqual(fixture.invalidLimit)

  let canceled = 0
  const oversized = new Response(new ReadableStream({ cancel() { canceled++ } }), { headers: { 'content-length': '6' } })
  expect(await fault(() => readCopilotResponseText(oversized, { maxResponseBytes: 5 }))).toEqual(fixture.oversized)
  expect(canceled).toBe(fixture.canceled)
  const response = new Response('offline')
  const returned = await copilotFetch({ pinned: pin, url: path, operation: 'chat completions', init: { method: 'POST', body: '{}' } }, {
    fetch: async (url, init) => {
      expect({ url, method: init?.method, redirect: init?.redirect, body: init?.body }).toEqual(fixture.request)
      return response
    },
  })
  expect(returned === response).toBe(fixture.sameResponse)
  expect(await readCopilotResponseText(returned)).toBe(fixture.text)

  const abort = new AbortController()
  const stopped = new Error('stopped')
  abort.abort(stopped)
  let abandoned
  const sameReason = await raceAbort(Promise.resolve('late'), abort.signal, value => { abandoned = value })
    .catch(error => error === stopped)
  expect(sameReason).toBe(fixture.sameAbortReason)
  expect(abandoned).toBe(fixture.abandoned)
})
