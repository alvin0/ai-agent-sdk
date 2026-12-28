import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { runtimePackages } from './rust-build/common.mts'

const files = ['sdk.d.ts', 'sdk.js', 'sdk_bg.wasm']
if (runtimePackages.some(({ wasmStage }) => files.some(file => !existsSync(join(wasmStage, file))))) {
  console.error('Workspace build needs the Rust artifacts, so run pnpm rust:artifacts first.')
  process.exitCode = 1
}
