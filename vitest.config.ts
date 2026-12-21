import { defineConfig } from 'vitest/config'

// Windows shells can report the drive letter in either case (`c:` from Git Bash,
// `C:` from PowerShell). Module ids then differ from the ids `vi.mock` registers,
// and mocks silently stop applying. Pin one spelling for the whole run.
const root = process.cwd().replace(/^[a-z]:/, drive => drive.toUpperCase())

export default defineConfig({
  root,
  test: {
    environment: 'node',
    setupFiles: process.env.SDK_TEST_RUST_BACKEND === undefined ? ['tests/vitest-rust-runtime.ts'] : [],
    include: ['tests/**/*.spec.ts', 'test-human/**/*.spec.ts'],
    // Integration specs reach real provider endpoints and need credentials, so
    // they stay out of the default run.
    exclude: ['tests/integration/**'],
  },
})
