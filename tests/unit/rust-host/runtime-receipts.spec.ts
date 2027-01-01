import { expect, it } from 'vitest'
import { linkedMemory } from "../../../packages/core/src/internal/rust-host/run-engine-memory.ts"
import { AgentTeam } from '../../../packages/core/src/agent/team/team.ts'
import { resolveSessionCall } from '../../../packages/core/src/internal/rust-host/run-session-call-config.ts'
import { DeliveryAckError, validateDeliveryAck } from '../../../packages/core/src/composition/delivery/ack.ts'
import { fixture } from '../helpers/team-batch-fixture.ts'

it.each([false, true])('captures the route and call defaults in order (runtime=%s)', runtime => {
  const log: string[] = []
  const capture = (label: string, values: Record<string, unknown>) => new Proxy(values, {
    get(target, key) { log.push(label + '.' + String(key)); return Reflect.get(target, key) },
  }) as never
  const base = { provider: 'test', model: 'test', maxTokens: 10 }
  const modalities = ['text']
  const definition = capture('d', { ...base, contextWindow: 400, inputModalities: modalities, effort: 'medium' })
  const current = runtime ? capture('r', { ...base, reasoningEffort: 'high' }) : undefined
  const override = capture('target', base)
  const result = resolveSessionCall(definition, current, capture('invocation', { model: override, maxTokens: 0 }))
  const source = runtime ? 'r' : 'd'
  expect(log).toEqual([source + '.provider', source + '.model', source + '.maxTokens',
    'd.contextWindow', 'd.inputModalities', runtime ? 'r.reasoningEffort' : 'd.effort',
    'invocation.model', 'invocation.maxTokens', 'target.provider', 'target.model'])
  expect(result.inputModalities).toBe(modalities)
  expect(result).toMatchObject({ maxTokens: 0, reasoningEffort: runtime ? 'high' : 'medium' })
  const failure = new Error('route')
  const target = { get provider(): never { throw failure } }
  let thrown
  try { resolveSessionCall(definition, current, { model: target } as never) } catch (cause) { thrown = cause }
  expect(thrown).toBe(failure)
})

it('registers a receiver after the roster and result cache read the attachment', async () => {
  const { team } = fixture()
  const host = new AgentTeam()
  const log: string[] = []
  try {
    host.attach(team.lead, {
      get name() { log.push('name'); return 'audit' },
      get role() { log.push('role'); return 'worker' as const },
    } as never)
    expect(log).toEqual(['name', 'role', 'name', 'name'])
    host.detach('audit')
  } finally { await host.dispose() }
})

it('releases a pending registration before publishing its callback error', async () => {
  const { team } = fixture({ collaboration: true, maxWorkers: 2 })
  await team.spawn({ name: 'first', task: 'Review' })
  const failure = new Error('mark')
  const log: string[] = []
  team.team.markPending = (name, until) => {
    log.push(name)
    void until!.then(() => log.push('released'))
    throw failure
  }
  const failed = team.spawn({ name: 'queued', task: 'Verify', dependsOn: ['first'] })
  await expect(failed.catch(error => { log.push('caught'); throw error })).rejects.toBe(failure)
  expect(log).toEqual(['queued', 'released', 'caught'])
})

it('retains delivery exception identity and own field order', () => {
  let thrown
  try { validateDeliveryAck(null, {} as never) } catch (cause) { thrown = cause }
  expect(thrown).toBeInstanceOf(DeliveryAckError)
  expect(Object.keys(thrown as object)).toEqual(['code', 'name'])
  expect(thrown).toMatchObject({ name: 'DeliveryAckError', code: 'OBSERVATION_ACK_INVALID',
    message: 'Observation acknowledgment is invalid' })
})

it('reads the current memory source once per call without falling back to a released handle', () => {
  const log: string[] = []
  const live = { get memoryRender() { log.push('port'); return (n: number) => JSON.stringify(String(n)) } }
  const retained = { get render() { log.push('retained'); return () => '' } }
  let closed = false
  const memory = linkedMemory(live as never, () => {
    log.push('source')
    return closed ? retained as never : undefined
  })
  expect(memory.render(300)).toBe('300')
  closed = true
  expect(memory.render(301)).toBe('')
  expect(log).toEqual(['source', 'port', 'source', 'retained'])
})
