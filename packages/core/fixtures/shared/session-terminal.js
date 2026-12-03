function deferred() {
  let resolve
  const promise = new Promise(done => { resolve = done })
  return { promise, resolve }
}

/** Check that a released provider cannot replace a sealed session's artifacts. */
export async function assertSessionTerminalClaim({ createAgentRuntime, ModelAdapter }) {
  const started = deferred(), lateResult = deferred(), stopped = deferred()
  const adapter = new class extends ModelAdapter {
    async * stream() {
      started.resolve()
      try {
        await lateResult.promise
        yield { type: 'block-end', index: 0, block: { type: 'text', text: 'late answer' } }
        yield { type: 'finish', reason: { kind: 'stop' } }
      } finally { stopped.resolve() }
    }
  }()
  const route = 'terminal-fixture'
  const runtime = await createAgentRuntime({ providers: [{
    kind: 'model-provider-plugin', apiVersion: 1, id: route, displayName: 'Terminal fixture',
    routes: [route], defaultModel: { provider: route, id: 'test' },
    setup(registrar) { registrar.registerAdapter([route], adapter) },
  }] })
  const session = runtime.agent({ id: route, instructions: 'Answer', compaction: false }).createSession()
  const handle = session.stream('start')
  const outcome = handle.result.then(() => undefined, error => error)
  await started.promise
  const cancelled = new AbortController()
  cancelled.abort()
  const closing = runtime.close({ signal: cancelled.signal })
  try {
    const report = await handle.report
    const rejection = await outcome
    const owner = await closing
    if (rejection?.code !== 'RUNTIME_OPERATION_ABORTED' || rejection.report !== report
      || owner.unsettledRuns !== 1 || owner.quiescenceEnd !== 'caller-abort') {
      throw new Error('the session lost its sealed terminal claim')
    }
    lateResult.resolve()
    await stopped.promise
    await session.whenIdle()
    if (await handle.report !== report || await outcome !== rejection) {
      throw new Error('late completion replaced the sealed public artifacts')
    }
  } finally { lateResult.resolve(); await stopped.promise }
  return true
}
