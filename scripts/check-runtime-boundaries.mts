#!/usr/bin/env node
import { builtinModules } from 'node:module'
import { existsSync, readFileSync } from 'node:fs'
import { relative, resolve } from 'node:path'
import {
  PACKAGE_RULES, discoverWorkspacePackages, importsInFile, listCodeFiles, maskNonCode,
} from './package-policy.mts'

const args = process.argv.slice(2)
const rootIndex = args.indexOf('--root')
const workspaceRoot = resolve(rootIndex === -1 ? process.cwd() : (args[rootIndex + 1] ?? ''))
const builtins = new Set([...builtinModules, ...builtinModules.map((name) => `node:${name}`)])
const forbiddenGlobals = new Set(['Buffer', 'process', '__dirname', '__filename'])
const nativePackagePrefix = '@alvin0/ai-agent-sdk-core-native-'
const nativeConditions = new Set(['node', 'node-addons', 'bun'])
const portableConditions = new Set(['browser', 'worker', 'workerd', 'edge-light', 'deno'])
// Node offers this call to libraries that also run elsewhere. The guarded form
// finds an optional host capability and yields undefined on any other runtime.
const optionalNodeCapability = /\.process\?\.getBuiltinModule\?\.\(/g
const emittedDirectories = ['dist', 'dist-edge', 'dist-edge-light', 'dist-web'] as const
const errors: string[] = []

type ExportRuntime = 'universal' | 'native' | 'portable'

function importsNativeBinding(specifier: string): boolean {
  return specifier.startsWith(nativePackagePrefix)
    || specifier.endsWith('.node')
    || specifier.split('/').includes('dist-node')
}

function conditionRuntime(condition: string, runtime: ExportRuntime): ExportRuntime {
  if (portableConditions.has(condition)) return 'portable'
  if (runtime === 'universal' && nativeConditions.has(condition)) return 'native'
  return runtime
}

function checkExportTargets(target: unknown, label: string, runtime: ExportRuntime): void {
  if (typeof target === 'string') {
    if (runtime !== 'native' && importsNativeBinding(target)) {
      errors.push(`${label}: native addon export outside a Node or Bun condition ${target}`)
    }
    return
  }
  if (target === null || typeof target !== 'object') return
  for (const [condition, value] of Object.entries(target)) {
    checkExportTargets(value, `${label}[${JSON.stringify(condition)}]`, conditionRuntime(condition, runtime))
  }
}

function checkFile(path: string): void {
  const display = relative(workspaceRoot, path).replaceAll('\\', '/')
  for (const imported of importsInFile(path)) {
    if (builtins.has(imported.specifier) || imported.specifier.startsWith('node:')) {
      errors.push(`${display}:${imported.line}: Node builtin import ${imported.specifier}`)
    }
    if (importsNativeBinding(imported.specifier)) {
      errors.push(`${display}:${imported.line}: native addon import ${imported.specifier}`)
    }
  }

  const sourceText = readFileSync(path, 'utf8')
  const code = maskNonCode(sourceText).replace(optionalNodeCapability, match => ' '.repeat(match.length))
  const identifierPattern = /\b(Buffer|process|__dirname|__filename)\b/g
  for (const match of code.matchAll(identifierPattern)) {
    if (match.index === undefined || match[1] === undefined || !forbiddenGlobals.has(match[1])) continue
    const line = code.slice(0, match.index).split('\n').length
    errors.push(`${display}:${line}: forbidden Node global ${match[1]}`)
  }
}

let checkedPackages = 0
let checkedFiles = 0
for (const pkg of discoverWorkspacePackages(workspaceRoot)) {
  const runtime = PACKAGE_RULES[pkg.manifest.name]?.runtime ?? pkg.manifest.aiAgentSdk?.runtime
  if (runtime !== 'universal' && runtime !== 'browser') continue
  checkedPackages += 1
  const manifestPath = relative(workspaceRoot, pkg.manifestPath).replaceAll('\\', '/')
  checkExportTargets(pkg.manifest.exports, `${manifestPath} exports`, 'universal')
  const roots = [pkg.sourceRoot, ...emittedDirectories.map(directory => resolve(pkg.root, directory))]
    .filter((value): value is string => value !== undefined)
  const seen = new Set<string>()
  for (const root of roots) {
    for (const file of listCodeFiles(root)) {
      if (seen.has(file)) continue
      seen.add(file)
      checkedFiles += 1
      checkFile(file)
    }
  }
}

// Human acceptance sources that claim a Universal/Edge deployment are checked
// by the same rule as published Universal packages. Their Node-side runners are
// intentionally excluded.
for (const relativePath of [
  'test-human/edge-chat/app.ts',
  'test-human/edge-chat/scripted-fixture.ts',
]) {
  const path = resolve(workspaceRoot, relativePath)
  if (!existsSync(path)) continue
  checkedFiles += 1
  checkFile(path)
}

if (errors.length > 0) {
  console.error(`Runtime-boundary check failed with ${errors.length} finding(s):`)
  for (const error of errors) console.error(`- ${error}`)
  process.exitCode = 1
} else {
  console.log(
    `Runtime-boundary check passed: ${checkedPackages} Universal/Browser package(s), `
    + `${checkedFiles} source/emitted file(s), zero findings.`,
  )
}
