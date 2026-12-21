import { defineConfig } from 'vitest/config'

export default defineConfig({
  resolve: {
    alias: {
      '@alvin0/ai-agent-sdk-protocol-openai-chat-completions': new URL('./src/index.ts', import.meta.url).pathname,
    },
  },
  test: {
    environment: 'node',
    setupFiles: ['../../tests/vitest-rust-runtime.ts'],
    include: [
      '../../tests/unit/chat-completions-serialize.spec.ts',
      '../../tests/unit/chat-completions-translate-text.spec.ts',
      '../../tests/unit/chat-completions-translate-tools.spec.ts',
      '../../tests/unit/chat-completions-translate-terminal.spec.ts',
      '../../tests/unit/chat-completions-errors.spec.ts',
      '../../tests/unit/chat-completions-surface.spec.ts',
      '../../tests/unit/chat-completions-rust-policy.spec.ts',
      '../../tests/unit/chat-completions-parity.spec.ts',
    ],
  },
})
