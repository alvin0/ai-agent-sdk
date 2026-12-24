import { defineConfig } from 'vitest/config'

export default defineConfig({
  resolve: {
    alias: {
      '@alvin0/ai-agent-sdk-provider-http': new URL('./src/index.ts', import.meta.url).pathname,
    },
  },
  test: {
    environment: 'node',
    setupFiles: ['../../tests/vitest-rust-runtime.ts'],
    include: [
      '../../tests/unit/http-errors.spec.ts',
      '../../tests/unit/http-provider.spec.ts',
      '../../tests/unit/sse.spec.ts',
      '../../tests/unit/provider-http/diagnostic-code.spec.ts',
      '../../tests/unit/provider-http/logger-deadline.spec.ts',
    ],
  },
})
