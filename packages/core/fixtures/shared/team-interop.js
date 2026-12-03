export async function assertTeamInterop(sdk, agent) {
  await assertLinkedDelivery(agent.AgentTeam)
  await assertCollaborationBoard(sdk, agent)
  await assertManagedWorkerPolicy(sdk, agent)
}

async function assertLinkedDelivery(AgentTeam) {
  const team = new AgentTeam({ id: 'interop', maxMessages: 1, mailboxOverflow: 'evict-oldest' })
  const entered = deferred()
  const gate = deferred()
  team.attach({
    definition: { id: 'lead' }, conversationId: 'interop-lead', isRunning: false,
    inject: () => 1, whenIdle: async () => {}, runPending: async () => {},
  })
  team.linkAgent({ name: 'remote', transport: {
    protocol: 'fixture', agentId: 'linked-agent',
    async send() {
      entered.resolve()
      await gate.promise
      return { kind: 'message', succeeded: true, text: 'linked answer', contextId: 'fixture' }
    },
  } })
  const first = team.followup('lead', 'remote', 'first')
  try {
    await Promise.race([entered.promise, first])
    await mustReject(() => team.followup('lead', 'remote', 'blocked'), /1-message mailbox limit/)
    gate.resolve()
    await first
    const second = await team.followup('lead', 'remote', 'second')
    const records = team.messages()
    if (records.length !== 1 || records[0]?.id !== second.messageId || second.result?.text !== 'linked answer') {
      throw new Error('Team mailbox did not retain the latest linked response')
    }
    await assertWaitGraph(team)
  } finally {
    gate.resolve()
    await first.catch(() => undefined)
    await team.dispose()
  }
}

async function assertWaitGraph(team) {
  const first = team.beginWait('lead', ['remote'])
  const second = team.beginWait('lead', ['remote'])
  first()
  first()
  await mustReject(() => team.beginWait('remote', ['lead']), /coordination cycle/)
  second()
  team.beginWait('remote', ['lead'])()
}

async function assertCollaborationBoard(sdk, agent) {
  const registry = new sdk.ModelRegistry()
  const lead = agent.defineAgent({ id: 'lead', provider: 'fixture', model: 'fixture', instructions: 'Fixture' })
  const managed = agent.createManagedAgentTeam({ registry, lead, collaboration: true })
  try {
    const board = managed.collaboration.board
    await mustReject(() => board.create('lead', { id: 'cycle', title: 'Cycle', blockedBy: ['cycle'] }),
      /task dependency cycle at 'cycle'/)
    await board.create('lead', { id: 'parent', title: 'Parent' })
    await board.create('lead', { id: 'child', title: 'Child', blockedBy: ['parent'] })
    await board.update('lead', { id: 'child', expectedRevision: 1, action: 'claim' })
    await mustReject(() => board.update('lead', { id: 'child', expectedRevision: 2, action: 'complete' }),
      /blocked tasks cannot complete/)
    await board.update('lead', { id: 'parent', expectedRevision: 1, action: 'claim' })
    await board.update('lead', { id: 'parent', expectedRevision: 2, action: 'complete' })
    const result = await board.update('lead', { id: 'child', expectedRevision: 2, action: 'complete', result: 'done' })
    if (result.status !== 'completed' || result.result !== 'done' || !result.ready || result.revision !== 3) {
      throw new Error('Collaboration board did not commit the completed task')
    }
  } finally {
    await managed.dispose()
    await managed.team.dispose()
  }
}

async function assertManagedWorkerPolicy(sdk, agent) {
  const entered = deferred()
  const release = deferred()
  const registry = new sdk.ModelRegistry()
  const adapter = new class extends sdk.ModelAdapter {
    rounds = 0
    async * stream() {
      if (this.rounds++ === 0) {
        entered.resolve()
        await release.promise
      }
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }()
  registry.registerAdapter(['fixture'], adapter)
  const lead = agent.defineAgent({ id: 'lead', provider: 'fixture', model: 'fixture', instructions: 'Fixture' })
  const managed = agent.createManagedAgentTeam({ registry, lead, autoLeadCoordination: false })
  try {
    await managed.spawn({ name: 'first', task: 'Write the fixture.', writes: ['./app\\'] })
    await Promise.race([entered.promise, managed.awaitWorker('first')])
    await mustReject(() => managed.spawn({ name: 'conflict', task: 'Overlap.', writes: ['app/file.ts'] }),
      /also writes app\/file\.ts/)
    const next = await managed.spawn({ name: 'next', task: 'Continue.',
      writes: ['app/file.ts'], dependsOn: ['first'],
    })
    if (next.status !== 'pending') throw new Error('Managed worker started before its dependency settled')
    release.resolve()
    const result = await managed.awaitWorker('next')
    if (adapter.rounds !== 2 || result?.succeeded !== true) {
      throw new Error('Managed worker did not complete once its dependency settled')
    }
  } finally {
    release.resolve()
    await managed.dispose()
    await managed.team.dispose()
  }
}

async function mustReject(action, matcher) {
  try {
    await action()
  } catch (error) {
    if (error instanceof Error && matcher.test(error.message)) return
    throw error
  }
  throw new Error(`Expected an error matching ${matcher}`)
}

function deferred() {
  let resolve
  const promise = new Promise(done => { resolve = done })
  return { promise, resolve }
}
