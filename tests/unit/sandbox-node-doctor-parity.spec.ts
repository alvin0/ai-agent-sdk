import { describe, expect, it, vi } from 'vitest'
import { checkSandboxDependencies, sandboxUnavailableReason } from '../../packages/sandbox-node/src/doctor.ts'
import { probeRunner } from '../../packages/sandbox-node/src/select.ts'
import fixture from '../fixtures/parity/sandbox-node/doctor.json' with { type: 'json' }

vi.mock('../../packages/sandbox-node/src/select.ts', async importOriginal => ({
  ...await importOriginal<typeof import('../../packages/sandbox-node/src/select.ts')>(),
  probeRunner: vi.fn(),
}))

describe('sandbox dependency diagnosis TypeScript recording', () => {
  it.each(fixture)('reports $platform with $available', ({ platform, available, result, reason, calls }) => {
    const probe = vi.mocked(probeRunner)
    probe.mockReset()
    probe.mockImplementation(id => id === available)
    const report = checkSandboxDependencies('/workspace', platform, 37)
    expect(report).toEqual(result)
    expect(sandboxUnavailableReason(report) ?? null).toBe(reason)
    expect(probe.mock.calls).toEqual(calls.map(({ id, root, timeout }) => [id, root, timeout]))
    expect(Object.isFrozen(report)).toBe(true)
    expect(Object.isFrozen(report.errors)).toBe(true)
    expect(Object.isFrozen(report.warnings)).toBe(true)
  })
})
