import { expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { SkillCatalog, defineSkillProvider } from '../../packages/core/src/agent/skill/index.ts'
import catalogRecording from '../fixtures/parity/skill/catalog-operations.json'
import journal from '../fixtures/parity/history/transactions.json'

it('replays canonical history append admission and atomic rejection', async () => {
  const history = new History({ maxEntries: 4 })
  for (const [index, writes] of journal.writes.entries()) {
    const result = await outcome(() => history.appendBatch(writes as unknown as Parameters<History['appendBatch']>[0])
      .map(row => row.seq))
    expect({
      result, entries: history.entries().map(row => row.seq), surface: history.surface().map(row => row.seq),
      generation: history.generation(),
    }).toEqual(journal.outcomes[index])
  }
})

it('replays eager and provider-backed catalog lookup and activation', async () => {
  let changed = false
  const effects: string[] = []
  const { candidate, operations, rows } = catalogRecording
  const catalog = new SkillCatalog([defineSkillProvider({
    kind: 'skill-provider', id: 'fixture',
    async list() { effects.push('list'); return [{ ...candidate, description: changed ? 'Changed' : candidate.description }] },
    async load(item) {
      effects.push('load')
      return { id: item.id, name: item.name, description: item.description, instructions: 'Use this skill.',
        resourceManifest: [{ path: 'notes.md' }] }
    },
    async readResource(_item, path) { effects.push('read:' + path); return 'remote notes' },
  })])
  for (const [index, [op, id, path]] of operations.entries()) {
    effects.length = 0
    const result = await outcome(async () => {
      switch (op) {
        case 'change': changed = true; return
        case 'discover': return (await catalog.discover()).map(item => [item.id, item.description])
        case 'read': return catalog.readResource(id!, path!)
        case 'activate': return (await catalog.activate(id!))?.description
        case 'load': return (await catalog.load(id!))?.description
        default: throw new Error(`Unexpected catalog operation '${op}'`)
      }
    })
    expect({ result, effects, active: catalog.isActivated('remote') }).toEqual(rows[index])
  }
})

async function outcome(fn: () => unknown) {
  try { return await fn() ?? null }
  catch (error) {
    const { name, message, code } = error as Error & { code?: string }
    return { name, message, ...(code === undefined ? {} : { code }) }
  }
}
