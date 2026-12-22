import { linkedTeamEffects, type LinkedStart } from "../../../packages/core/src/internal/rust-host/run-linked-team-effects.ts"
import { teamDeliveryConfig } from "../../../packages/core/src/internal/rust-host/run-team-delivery-config.ts"
import { managedTeamGlue } from "../../../packages/core/src/internal/rust-host/run-managed-team.ts"
import { captureManaged } from '../../../packages/core/src/internal/rust-host/run-team-admission.ts'
import { expect, it, vi } from 'vitest'
import * as policies from '../../../packages/core/src/internal/rust-host/agent-policy.ts'
import { waitDeadline } from '../../../packages/core/src/internal/rust-host/run-team-limits.ts'
import { agentPolicy } from '../../../packages/core/src/internal/rust-host/agent-policy.ts'
import { workerGuards, overlayFacts, captureWorkerSetup } from '../../../packages/core/src/internal/rust-host/run-worker-setup.ts'
import {
  controlScope, memberCallScope, peerScope, workerAdmissionScope, workerCallScope,
} from '../../../packages/core/src/internal/rust-host/run-team-scopes.ts'
import { sessionPublication, wakePublication } from '../../../packages/core/src/internal/rust-host/run-team-publication.ts'
import { bindSetupReceipts, checkAddresses, memberQueue, queueBindings } from '../../../packages/core/src/internal/rust-host/run-team-setup-batch.ts'
import { teamObservers } from '../../../packages/core/src/internal/rust-host/run-team-observers.ts'
import type { Update } from '../../../packages/core/src/internal/rust-host/run-team-wire.ts'

it('admits one worker definition and option snapshot for all access combinations', () => {
  for (let mask = 0; mask < 64; mask++) {
    const trace: string[] = []
    const flag = (n: number) => Boolean(mask & (1 << n))
    const def = {
      ...(flag(0) ? { id: 'worker' } : {}),
      get tools() { trace.push('definition.tools'); return flag(1) ? [1] : [] },
    } as unknown as Parameters<typeof overlayFacts>[2]
    if (flag(2)) Object.freeze(def)
    const options = {
      get tools() { trace.push('options.tools'); return flag(3) ? [] : undefined },
    } as unknown as Parameters<typeof overlayFacts>[3]
    const source = flag(5) ? 'factory' : 'lead'
    const expected = flag(5) || flag(3) ? 'own' : flag(4) ? 'strip' : 'inherit'
    const definition = expected === 'strip' ? 'strip'
      : flag(3) && flag(1) ? 'override'
      : flag(2) && flag(0) ? 'reuse' : 'clone'
    expect(agentPolicy('teamPortWorkerOverlay', overlayFacts(source, !flag(4), def, options))).toMatchObject({ access: expected, definition })
    expect(trace).toEqual(['options.tools', 'definition.tools'])
  }
})

it('captures the worker source once and preserves factory, template and lead precedence', () => {
  type Args = Parameters<typeof captureWorkerSetup>
  for (const [flags, source] of [
    [{ workerFactory() {} }, 'factory'], [{ workerTemplate: {} }, 'worker'],
    [{ inheritLeadTools: false }, 'lead'], [{}, 'template'],
  ] as const) {
    const reads: string[] = []
    const lead = Object.freeze({
      get experimentalCodeMode() { reads.push('code'); return undefined },
      get skills() { reads.push('skills'); return [] },
    })
    const host = { get definition() { reads.push('definition'); return lead } } as unknown as Args[1]
    const options = {
      lead, ...flags,
      get lifecycleHooks() { reads.push('hooks'); return undefined },
      get autoLeadCoordination() { reads.push('auto'); return false },
    } as unknown as Args[0]
    const captured = captureManaged(options).options
    expect(captureWorkerSetup(captured, host, options).source).toBe(source)
    expect(captured.autoLeadCoordination).toBe(false)
    expect(reads.sort()).toEqual(['auto', 'code', 'definition', 'hooks', 'skills'])
    expect(captureManaged({ ...options, collaboration: true }).options.collaboration).toBe(true)
  }
})

it('does not publish a partial batch for duplicate or unknown addresses', async () => {
  for (const ids of [[], [1, 1], [2, 3], [2], [1, 2, 3]]) {
    const submit = bindSetupReceipts<{ member: number }, number>(() => {
      return ids.map(id => [id, { status: 'accepted', value: id }] as [number, { status: 'accepted'; value: number }])
    })
    const receipts = await Promise.allSettled([submit({ member: 1 }), submit({ member: 2 })])
    for (const receipt of receipts) {
      expect(receipt).toMatchObject({ status: 'rejected', reason: { message: 'Invalid Rust worker setup receipt batch' } })
    }
  }
  expect(() => checkAddresses(new Map([[1, true]]), [[2, false]], false)).toThrow('Invalid Rust team publication address')
})

it('honors the reentrant drain mode for member commands and the microtask break for setup', async () => {
  for (const drain of [true, false]) {
    const order: number[] = []
    const entry = { reject: vi.fn() }
    const queue = memberQueue<typeof entry>(batch => {
      order.push(...batch.keys())
      if (batch.has(1)) queue.add(2, entry)
    }, drain ? queueBindings().member : queueBindings().setup)
    queue.add(1, entry)
    queueMicrotask(() => order.push(3))
    await Promise.resolve()
    await Promise.resolve()
    expect(order).toEqual(drain ? [1, 2, 3] : [1, 3, 2])
    expect(entry.reject).not.toHaveBeenCalled()
  }
})

it('delivers admissions before responses, then wakes before ready and preserves mail order', () => {
  const order: string[] = []
  const mark = (key: string) => () => { order.push(key) }
  const packet = {
    admissions: [{}], timeline: [], progress: [], members: [[1, {}]], woken: [[2, {}]], removed: [3],
    redirects: [{}], ready: [5], mail: [{}], cancelSetups: [6], prepareSetups: [7], activations: [{}], wakeLead: true,
  } as unknown as Update
  sessionPublication(packet, {
    admit: mark('admit'), timeline: mark('timeline'), progress: mark('progress'), ready: mark('ready'),
    redirect: mark('redirect'), resume: mark('resume'),
    wake: row => wakePublication(row, {
      deliver: mark('mail'), cancel: mark('cancel'), prepare: mark('prepare'), forget: mark('forget'),
      activate: mark('activate'), wakeLead: mark('lead'),
    }),
  }, mark('reply'))
  expect(order).toEqual(['admit', 'timeline', 'progress', 'reply', 'resume', 'redirect',
    'mail', 'cancel', 'prepare', 'forget', 'activate', 'lead', 'ready'])
})

it('retains abort reason identity and releases every owned subscription', () => {
  const peer = new AbortController()
  const caller = new AbortController()
  const remove = vi.spyOn(caller.signal, 'removeEventListener')
  const scopes = [
    peerScope(peer.signal, caller.signal, null),
    workerAdmissionScope(peer.signal, caller.signal),
    controlScope(peer.signal, caller.signal),
  ]
  const cause = { aborted: true }
  caller.abort(cause)
  for (const scope of scopes) {
    expect(scope.signal.reason).toBe(cause)
    scope.dispose()
  }
  expect(remove).toHaveBeenCalledTimes(3)
  const early = peerScope(peer.signal, caller.signal, null)
  expect(early.signal.reason).toBe(cause)
  early.dispose()
})

it('uses the worker deadline error on referenced and unreferenced clocks', () => {
  vi.useFakeTimers()
  const clock = new AbortController()
  const timer = vi.spyOn(AbortSignal, 'timeout').mockReturnValue(clock.signal)
  try {
    const owner = new AbortController()
    const queued = memberCallScope(new AbortController(), 8)
    const worker = workerCallScope(owner.signal, 8)
    const released = workerCallScope(owner.signal, 8)
    released.dispose()
    clock.abort()
    vi.advanceTimersByTime(8)
    expect(released.signal.aborted).toBe(false)
    for (const scope of [queued, worker]) {
      expect(scope.signal.reason).toMatchObject({ name: 'TimeoutError', code: 'TEAM_WORKER_TIMEOUT' })
      scope.dispose()
    }
  } finally { timer.mockRestore(); vi.useRealTimers() }
})

it('orders local and team observers by role', async () => {
  const calls: string[] = []
  const { leadInvocation, reportWorker } = teamObservers({
    agentObserver(name) { calls.push(name) },
  }, { onWorkerEvent() { calls.push('worker local') } } as unknown as Parameters<typeof teamObservers>[1], { timeout: 1000, lead: ['team', 'local'], worker: ['local', 'team'] })
  const event = {} as Parameters<NonNullable<typeof reportWorker>>[1]
  await reportWorker!('worker', event)
  const invocation = leadInvocation('lead', { onEvent() { calls.push('lead local') } })
  await invocation?.onEvent?.(event)
  expect(calls).toEqual(['worker local', 'worker', 'lead', 'lead local'])
})

function setupSettlement(result: object, prepared: boolean, thrown: boolean, aborted: boolean, timer: boolean) {
  return agentPolicy<{ action: { key: string } }>('teamPortWorkerResult', { ...result, prepared, thrown, aborted, timer })
}

it('keeps stale, timeout, user failure and cancelled peer settlements distinct', () => {
  const failed = { kind: 'failed', message: 'failed' } as const
  expect(setupSettlement({ ...failed, expired: true }, false, true, false, false).action.key).toBe('timeout')
  expect(setupSettlement(failed, false, true, false, false).action.key).toBe('rethrow')
  expect(setupSettlement(failed, true, false, false, false).action.key).toBe('failure')
  expect(setupSettlement({ kind: 'stale' }, true, false, false, false).action.key).toBe('lost')
  expect(agentPolicy('teamPortFacadeClose', [true, true])).toBe('retired')
  expect(() => agentPolicy('teamPortFacadeStop', { reason: 'steered' })).toThrow('invalid host progress stop reason')
  expect(() => agentPolicy('teamPortFacadeStop', { reason: null })).toThrow('invalid host progress stop reason')
  expect(agentPolicy('teamPortFacadeStop', {})).toBe('host')
  expect(agentPolicy('teamPortFacadeStop', { reason: 'run-ended' })).toBe('run-ended')
})

it('keeps exact hook truthiness and strict false for worker inheritance', () => {
  const large = 1n << 2048n
  const lead = { lifecycleHooks: {
    zero: [{ async: 0n }], large: [{ async: large }], negative: [{ async: -large }],
    nan: [{ async: NaN }], infinite: [{ async: Infinity }],
  } } as unknown as Parameters<typeof workerGuards>[0]
  expect(workerGuards(lead, undefined)(undefined).unsharedHooks).toEqual(['zero', 'nan'])
  for (const inherit of [0n, large, -large]) {
    const definition = { id: 'w' } as Parameters<typeof overlayFacts>[2]
    expect(agentPolicy('teamPortWorkerOverlay', overlayFacts('lead', inherit as unknown as boolean, definition, {}))).toMatchObject({ access: 'inherit' })
  }
})

it('selects an available timer reason before a factory throw, and abort before a lost reservation', () => {
  const failed = { kind: 'failed', message: 'deadline', expired: true } as const
  expect(setupSettlement(failed, true, true, true, true)).toMatchObject({ action: { op: 'throw', key: 'timer' }, release: true })
  expect(setupSettlement(failed, true, true, true, false)).toMatchObject({
    action: { op: 'throw', key: 'timeout' }, errorName: 'TimeoutError', message: 'deadline',
  })
  expect(setupSettlement({ kind: 'stale' }, true, false, true, false).action.key).toBe('abort')
})

it('captures non-plain delivery entries once and binds only Rust-selected observer handles', () => {
  const read = vi.fn(() => 32)
  const team = Object.create({ inherited: true }, { maxMessageBytes: { enumerable: true, get: read } }) as Parameters<typeof teamDeliveryConfig>[0]
  expect(teamDeliveryConfig(team)).toBeUndefined()
  expect(read).toHaveBeenCalledTimes(1)
  const onEvent = vi.fn()
  const packet = teamDeliveryConfig({ maxMessageBytes: 32, maxMembers: 3, onEvent })
  expect(packet?.observer).toBe(onEvent)
  expect(packet?.messageByteLimit).toBe(32)
  expect(packet?.delivery).toEqual({ maxMembers: 3 })
})

it('keeps the first queued resolver and rejects the second with its Rust queue error', async () => {
  const submit = bindSetupReceipts<{ member: number }, number>(rows =>
    rows.map(({ member }) => [member, { status: 'accepted', value: member }]))
  const first = submit({ member: 4 })
  await expect(submit({ member: 4 })).rejects.toThrow('A worker setup receipt is already queued')
  await expect(first).resolves.toBe(4)
})

it('waits for all setup receipts but races only live named wait callbacks in target order', async () => {
  const signal = new AbortController().signal
  const names = new Map([[2, 'second'], [3, 'third']])
  let release!: () => void
  const pending = new Promise<void>(resolve => { release = resolve })
  const waits = managedTeamGlue<{
    waitForSetups(ids: number[], signal: AbortSignal): Promise<void>
    publicWaitMember(callback: (name: string) => Promise<void>): (ids: number[], ms: null, signal: AbortSignal) => Promise<void>
  }>("managedFlow", ["waits", { ensureSetup: (id: number) => id === 2 ? pending : Promise.reject(new Error("setup")),
    pendingFor: () => undefined, nameOf: (id: number) => names.get(id), ignore() {}, steering: undefined }])
  const done = vi.fn()
  const setups = waits.waitForSetups([1, 2], signal).then(done)
  const seen: string[] = []
  await waits.publicWaitMember(name => {
    seen.push(name)
    return name === 'second' ? pending : Promise.resolve()
  })([2, 1, 3], null, signal)
  expect(seen).toEqual(['second', 'third'])
  expect(done).not.toHaveBeenCalled()
  release()
  await setups
  expect(done).toHaveBeenCalledTimes(1)
})

it('settles every colliding member promise without displacing the original resolver', async () => {
  const queue = memberQueue<{ resolve(): void; reject(error: unknown): void }>(
    rows => rows.forEach(row => row.resolve()), queueBindings().member,
  )
  const add = () => new Promise<void>((resolve, reject) => queue.add(7, { resolve, reject }))
  const results = await Promise.allSettled([add(), add(), add()])
  expect(results.map(row => row.status)).toEqual(['fulfilled', 'rejected', 'rejected'])
})

it('rejects retired sends exactly once even when the transport completes after detach', async () => {
  const engine = {
    linkPeer: () => '[1,{}]', unlinkPeer: () => '[8]', finishLinkedSend: vi.fn(),
  }
  const links = linkedTeamEffects(engine as unknown as Parameters<typeof linkedTeamEffects>[0], () => {}, { teamId: 't' })
  let complete!: () => void
  const request = new Promise<void>(resolve => { complete = resolve })
  const detach = links.linkAgent({ name: 'peer', transport: { send: () => request } } as unknown as Parameters<typeof links.linkAgent>[0])
  const send = links.send({ kind: 'linked', peer: 1, sendId: 8, timeoutMs: null,
    ready: { id: 8, peer: 1, kind: 'linked', input: {} } } as LinkedStart)
  detach()
  await expect(send).rejects.toThrow('linked agent is no longer attached')
  complete()
  await Promise.resolve()
  expect(engine.finishLinkedSend).not.toHaveBeenCalled()
  await expect(links.whenIdle('peer')).rejects.toThrow('linked agent is no longer attached')
})

it('captures a wait deadline before validating the timeout', () => {
  let reads = 0
  waitDeadline({ get timeoutMs() { if (++reads > 1) throw Error('reread'); return 1000 } })
  expect(reads).toBe(1)
})

it('retires missing work even if the linked transport is still draining', () => {
  const facts = { effect: 'linked', capability: 'linked', draining: true }
  expect(agentPolicy('teamPortPeerStart', { ...facts, pending: false })).toBe('retired')
  expect(agentPolicy('teamPortPeerStart', { ...facts, pending: true })).toBe('wait')
})

it('settles the ready delivery when starting a co-published wake throws', async () => {
  const ready = (id: number) => ({ id, peer: 1, kind: 'linked', input: {} })
  const engine = {
    linkPeer: () => '[1,{}]',
    finishLinkedSend: vi.fn()
      .mockReturnValueOnce(JSON.stringify({ completion: 'rejectResult', error: 'first', wake: { peer: 1 }, ready: ready(9) }))
      .mockReturnValueOnce(JSON.stringify({ completion: 'rejectResult', error: 'second' })),
  }
  const links = linkedTeamEffects(engine as unknown as Parameters<typeof linkedTeamEffects>[0], () => {}, { teamId: 't' })
  const send = vi.fn(async () => undefined)
  links.linkAgent({ name: 'peer', transport: { send } } as unknown as Parameters<typeof links.linkAgent>[0])
  const dispatch = policies.agentPolicy
  let wakes = 0
  const spy = vi.spyOn(policies, 'agentPolicy').mockImplementation((operation, input, effect) => {
    if (operation === 'teamPortPeerLookup' && Array.isArray(input) && input[0]) {
      wakes++
      throw Error('wake failed')
    }
    return dispatch(operation, input, effect)
  })
  try {
    const start = (sendId: number) => links.send({ kind: 'linked', peer: 1, sendId, timeoutMs: null,
      ready: sendId === 8 ? ready(8) : null } as LinkedStart)
    const results = await Promise.allSettled([start(8), start(9)])
    expect(wakes).toBe(1)
    expect(send).toHaveBeenCalledTimes(2)
    expect(results).toMatchObject(['first', 'second'].map(message => ({ status: 'rejected', reason: { message } })))
  } finally {
    spy.mockRestore()
  }
})

it('keeps peer transport entry synchronous and rejects with the exact thrown cause', async () => {
  const trace: string[] = []
  const failure = new Error('transport')
  const engine = {
    linkPeer: () => '[1,{}]',
    finishLinkedSend(packet: string) {
      const receipt = JSON.parse(packet)
      trace.push(receipt.kind, String(receipt.started))
      return JSON.stringify({ completion: 'rejectCause', event: 'member-run-error', error: receipt.error })
    },
  }
  const links = linkedTeamEffects(engine as never, event => trace.push(event.type), { teamId: 't' })
  const transport = {
    send() {
      trace.push(this === transport ? 'transport' : 'wrong receiver')
      throw failure
    },
  }
  links.linkAgent({ name: 'peer', transport } as never)
  const ready = { id: 8, peer: 1, kind: 'linked', input: { get text() { trace.push('text'); return 'hi' } } }
  const pending = links.send({ kind: 'linked', peer: 1, sendId: 8, timeoutMs: null,
    get ready() { trace.push('ready'); return ready },
  } as unknown as LinkedStart)
  expect(trace).toEqual(['member-linked', 'ready', 'ready', 'member-run-start', 'text', 'transport', 'threw', 'true', 'member-run-error'])
  await expect(pending).rejects.toBe(failure)
  await links.whenIdle('peer')
  await expect(links.whenIdle('missing', AbortSignal.abort(failure))).rejects.toBe(failure)
})
