import { defineConfig } from 'vitest/config'

export default defineConfig({
  test: { environment: 'node', include: [
    '../../tests/unit/sandbox.spec.ts',
    '../../tests/unit/sandbox-approval-capture.spec.ts',
    '../../tests/unit/sandbox-parity.spec.ts',
    '../../tests/unit/sandbox-portable-policy.spec.ts',
  ] },
})
