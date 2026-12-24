import { defineConfig } from 'vitest/config'

export default defineConfig({
  resolve: { alias: {
    '@alvin0/ai-agent-sdk-a2a/client': new URL('./src/client.ts', import.meta.url).pathname,
    '@alvin0/ai-agent-sdk-a2a/server': new URL('./src/server.ts', import.meta.url).pathname,
    '@alvin0/ai-agent-sdk-a2a': new URL('./src/index.ts', import.meta.url).pathname,
  } },
  test: { environment: 'node', setupFiles: ['../../tests/support/rust-runtime/a2a.ts'],
    include: ['../../tests/unit/a2a-protocol.spec.ts',
    '../../tests/unit/a2a-cancellation.spec.ts', '../../tests/unit/a2a-request-lifetime.spec.ts'] },
})
