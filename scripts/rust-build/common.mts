import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'
import rawPlatforms from './platforms.json' with { type: 'json' }

interface Platform {
  readonly target: string
  readonly suffix: string
  readonly os: string
  readonly cpu: string
  readonly libc?: string
}

export const workspace = fileURLToPath(new URL('../..', import.meta.url))
export const nativePrefix = '@alvin0/ai-agent-sdk-core-native-'
export const platforms: readonly Platform[] = rawPlatforms
export const cargoTarget = resolve(workspace, process.env.CARGO_TARGET_DIR ?? 'target')
export const wasmStage = resolve(cargoTarget, 'sdk-wasm')
export const corePackage = resolve(workspace, 'packages/core')
// Native ABI revisions must agree with native_sdk_abi in rust/native/src/lib.rs.
const addonPackages = {
  a2a: { wasmFeature: 'companion-a2a', nativeAbi: 907, nodeOnly: true },
  mcp: { wasmFeature: 'companion-mcp', nativeAbi: 904 },
  sandbox: { wasmFeature: 'companion-sandbox', nativeAbi: 906 },
  'protocol-responses': { wasmFeature: 'wire-responses', nativeAbi: 4 },
  'protocol-openai-chat-completions': { wasmFeature: 'wire-openai-chat-completions', nativeAbi: 5 },
  'protocol-anthropic-messages': { wasmFeature: 'wire-anthropic-messages', nativeAbi: 3 },
  'protocol-gemini-interactions': { wasmFeature: 'wire-gemini-interactions', nativeAbi: 4 },
} as const

export interface RuntimePackage {
  readonly slug: string
  readonly root: string
  readonly wasmStage: string
  readonly edgeWasmFilename: string
  readonly nativeAbi: number
  readonly wasmFeature?: string
  readonly nodeOnly?: true
}

export const runtimePackages: readonly RuntimePackage[] = [
  { slug: 'core', root: corePackage, wasmStage, edgeWasmFilename: 'sdk_bg.wasm', nativeAbi: 1008 },
  ...Object.entries(addonPackages).map(([slug, options]) => ({
    slug,
    root: resolve(workspace, 'packages', slug),
    wasmStage: resolve(cargoTarget, `sdk-wasm-${slug}`),
    edgeWasmFilename: `${slug}-sdk_bg.wasm`,
    ...options,
  })),
]

export function runtimePackage(slug: string): RuntimePackage {
  const selected = runtimePackages.find(value => value.slug === slug)
  if (!selected) throw new Error(`Unknown Rust-backed SDK package ${slug}`)
  return selected
}

interface ExecutionOptions {
  readonly cwd?: string
  readonly env?: NodeJS.ProcessEnv
}

export function execute(executable: string, args: readonly string[], options: ExecutionOptions = {}): string {
  const { cwd = workspace, env = process.env } = options
  const result = spawnSync(executable, args, { cwd, env, stdio: ['inherit', 'pipe', 'inherit'], encoding: 'utf8' })
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(`${executable} ${args.join(' ')} exited with status ${result.status}`)
  return result.stdout
}

export function rust(tool: 'cargo' | 'rustc', args: readonly string[]): string {
  const binary = execute('rustup', ['which', tool]).trim()
  const env = tool === 'cargo' ? { ...process.env, RUSTC: process.env.RUSTC ?? rustcPath() } : process.env
  return execute(binary, args, { env })
}

const rustcPath = (): string => execute('rustup', ['which', 'rustc']).trim()

export function nativePlatform(target?: string): Platform {
  const selected = target ?? rust('rustc', ['-vV']).match(/^host: (.+)$/m)?.[1]
  const result = platforms.find(platform => platform.target === selected)
  if (!result) throw new Error(`Unsupported native npm target: ${selected}`)
  return result
}

export function npm(args: readonly string[], cwd: string): string {
  if (process.platform !== 'win32') return execute('npm', args, { cwd })
  const cli = resolve(process.execPath, '../node_modules/npm/bin/npm-cli.js')
  return execute(process.execPath, [cli, ...args], { cwd })
}
