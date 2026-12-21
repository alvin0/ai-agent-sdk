import { defineConfig } from 'vitest/config'

export default defineConfig({
  resolve: { alias: {
    '@alvin0/ai-agent-sdk-mcp/client': new URL('./src/client.ts', import.meta.url).pathname,
    '@alvin0/ai-agent-sdk-mcp/server': new URL('./src/server.ts', import.meta.url).pathname,
    '@alvin0/ai-agent-sdk-mcp': new URL('./src/index.ts', import.meta.url).pathname,
  } },
  test: { environment: 'node', setupFiles: ['../../tests/support/rust-runtime/mcp.ts'], include: [
    '../../tests/unit/mcp.spec.ts',
    '../../tests/unit/mcp-client-policy.spec.ts',
    '../../tests/unit/mcp-close-wait.spec.ts',
  ] },
})
