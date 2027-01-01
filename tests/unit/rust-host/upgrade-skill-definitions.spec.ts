import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  defineSkill, SkillCandidateValidationError, SkillCatalog, validateCandidate,
} from '@alvin0/ai-agent-sdk-core/skills'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const alpha = defineSkill({ id: 'alpha', description: 'First.', instructions: 'Read.' })
const review = defineSkill({
  id: 'review', description: 'Final review.', instructions: 'Check.',
  whenToUse: 'After editing.', invocation: { userInvocable: false },
  resources: { 'B.md': 'one', 'a.md': 'two 🍎' },
  resourceManifest: [{ path: 'a.md', sizeBytes: 12 }, { path: 'appendix.md', sizeBytes: 123 }],
  source: 'app', provider: 'handbook', resourceBase: { kind: 'opaque', value: 'review:1' },
  path: 'v1/review', metadata: { version: 2 },
})

function failure(call: () => unknown) {
  try { call() } catch (error) {
    if (error instanceof Error) return error.message
    throw error
  }
  throw new Error('Expected catalog rejection')
}

function rejected(provider: string) {
  try { validateCandidate(review, provider) } catch (error) {
    if (error instanceof SkillCandidateValidationError) return { reason: error.reason, message: error.message }
    throw error
  }
  throw new Error('Expected provider rejection')
}

it('publishes sorted skill summaries and charges complete definition bytes', async () => {
  const catalog = new SkillCatalog([review, alpha])
  const listed = await catalog.discover()
  await catalog.activate('review')
  await catalog.activate('alpha')
  const active = catalog.activatedSummaries()
  const bytes = new TextEncoder().encode(JSON.stringify(review)).length
  const limited = (limit: number) => new SkillCatalog([review], { maxCatalogBytes: limit })
  const exact = (await limited(bytes).discover()).length
  const tooLarge = failure(() => limited(bytes - 1))
  const repeated = failure(() => defineSkill({ ...alpha, resourceManifest: [{ path: 'one' }, { path: 'one' }] }))
  const zeroBytes = failure(() => limited(0))
  const zeroCount = failure(() => new SkillCatalog([review], { maxSkills: 0 }))
  const invalidManifest = failure(() => new SkillCatalog([
    { ...alpha, resourceManifest: [{ path: '../hidden' }] },
  ]))
  const report = {
    invalidManifest,
    mismatch: rejected('foreign'), listed, active, review, bytes, exact, tooLarge, repeated, zeroBytes, zeroCount,
  }
  expect(report).toEqual(JSON.parse(readFileSync(join(file, 'skill_definitions.json'), 'utf8')))
})
