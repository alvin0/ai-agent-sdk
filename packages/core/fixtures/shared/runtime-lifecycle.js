function deferred() {
  let resolve
  const promise = new Promise(done => { resolve = done })
  return { promise, resolve }
}

function requireClosedError(action, code) {
  try { action() } catch (error) {
    if (error?.code === code) return
    throw error
  }
  throw new Error(`runtime admission did not fail with ${code}`)
}

function assertSealedCatalog(error, report) {
  const catalog = report.operations.find(row => row.kind === 'model-catalog')
  if (error?.code !== 'RUNTIME_OPERATION_ABORTED' || report.state !== 'closed'
    || report.quiescenceEnd !== 'caller-abort' || catalog?.activeAtClose !== 1
    || catalog.aborted !== 1 || catalog.settled !== 0 || catalog.unsettled !== 1) {
    throw new Error('runtime close did not seal and report the hanging catalog operation')
  }
}

/** Exercise shutdown and hanging operation sealing through the installed SDK. */
export async function assertRuntimeLifecycle({ createAgentRuntime, ModelAdapter }) {
  const started = deferred(), pending = deferred(), finished = deferred()
  const adapter = new class extends ModelAdapter {
    async listModels(provider) {
      started.resolve()
      try {
        await pending.promise
        return [{ id: 'late', name: 'Late', provider }]
      } finally { finished.resolve() }
    }
  }()
  const route = 'close-fixture'
  const runtime = await createAgentRuntime({
    providers: [{ kind: 'model-provider-plugin', apiVersion: 1, id: route, displayName: 'Close fixture',
      routes: [route], setup(registrar) { registrar.registerAdapter([route], adapter) },
    }],
  })
  const failed = runtime.modelCatalog(route).then(() => undefined, error => error)
  await started.promise
  const caller = new AbortController()
  caller.abort()
  const closing = runtime.close({ signal: caller.signal })
  try {
    if (runtime.close({ get signal() { throw new Error('late close options read') } }) !== closing) {
      throw new Error('concurrent close did not return the first promise')
    }
    const admit = () => runtime.agent({ id: 'late', instructions: 'Should not be admitted' })
    requireClosedError(admit, 'RUNTIME_CLOSING')
    assertSealedCatalog(await failed, await closing)
    requireClosedError(admit, 'RUNTIME_CLOSED')
  } finally { pending.resolve(); await finished.promise }
  return true
}
