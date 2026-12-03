import assert from 'node:assert/strict'

export async function assertSkillActivationPolicy({ SkillCatalog, defineSkillProviderPlugin }) {
  let locator = { z: ['\ud800', -0], a: { key: 'x' } }
  let resourceBase = 'bundle-v1'
  let loadCount = 0
  let loadGate
  let loadStarted
  const provider = defineSkillProviderPlugin({
    id: 'fixture-skills',
    async list() {
      return {
        revision: 'same-list-revision',
        candidates: [{
          id: 'fixture-skill',
          name: 'Fixture',
          description: 'Skill fixture',
          source: 'fixture-catalog',
          provider: 'fixture-skills',
          locator,
        }],
      }
    },
    async load(reference) {
      loadCount += 1
      loadStarted?.()
      await loadGate
      return {
        id: reference.id,
        name: 'Fixture',
        description: 'Skill fixture',
        source: reference.source,
        instructions: 'Fixture instructions',
        resourceBase: { kind: 'opaque', value: resourceBase },
      }
    },
  })

  const catalog = new SkillCatalog([provider])
  const saved = await assertRevisionIdentity(catalog, value => { locator = value })
  await assertRestorePolicy(new SkillCatalog([provider]), saved, () => loadCount, value => { resourceBase = value })
  await assertStaleLoad(catalog, value => { locator = value }, (gate, started) => {
    loadGate = gate
    loadStarted = started
  })
}

async function assertRevisionIdentity(catalog, setLocator) {
  const locator = { a: { key: 'x' }, z: ['\ud800', -0] }
  await catalog.discover()
  await catalog.activate('fixture-skill')
  const [saved] = catalog.activatedSkillReferences()
  assert.equal(Object.isFrozen(saved.locator), true)
  setLocator(locator)
  await catalog.discover()
  assert.equal(catalog.activatedSkillReferences()[0], saved)

  locator.z[1] = 0
  await catalog.discover()
  assert.equal(catalog.isActivated('fixture-skill'), false)
  await catalog.activate('fixture-skill')
  locator.z[0] = '\ufffd'
  await catalog.discover()
  assert.equal(catalog.isActivated('fixture-skill'), false)

  setLocator([Array.from({ length: 1024 }, () => ({})), Array.from({ length: 1024 }, () => ({}))])
  await catalog.discover()
  await catalog.activate('fixture-skill')
  assert.equal(catalog.isActivated('fixture-skill'), true)
  await catalog.discover()
  assert.equal(catalog.isActivated('fixture-skill'), false)
  return saved
}

async function assertRestorePolicy(restored, saved, loadCount, setResourceBase) {
  const beforeRestore = loadCount()
  await assert.rejects(restored.restoreReference({ ...saved, provider: 'other-provider' }), {
    code: 'SKILL_REFERENCE_INVALID',
  })
  assert.equal(loadCount(), beforeRestore)
  setResourceBase('bundle-v2')
  await assert.rejects(restored.restoreReference(saved), { code: 'SKILL_REFERENCE_UNAVAILABLE' })
  assert.equal(restored.isActivated('fixture-skill'), false)
  setResourceBase('bundle-v1')
  await restored.restoreReference(saved)
  assert.deepEqual(restored.activatedSkillReferences(), [saved])
}

async function assertStaleLoad(catalog, setLocator, setGate) {
  setLocator({ generation: 1 })
  await catalog.discover()
  let signalStarted
  const started = new Promise(resolve => { signalStarted = resolve })
  let unblock
  const gate = new Promise(resolve => { unblock = resolve })
  setGate(gate, signalStarted)
  const activation = catalog.activate('fixture-skill')
  await started
  setLocator({ generation: 2 })
  await catalog.discover()
  unblock()
  await assert.rejects(activation, /changed while its instructions were loading/)
  assert.equal(catalog.isActivated('fixture-skill'), false)
}
