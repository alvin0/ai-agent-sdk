import type { FileHandle } from 'node:fs/promises'
import { filesystemTask } from './filesystem-effects.ts'

export async function ensureSafeRoot(input: string): Promise<string> {
  return (await filesystemTask('journal.fs.root', typeof input === 'string' ? input : null)).result as string
}

export async function ensureRuntimeRoot(input: string): Promise<string> {
  return (await filesystemTask('journal.fs.runtimeRoot', typeof input === 'string' ? input : null)).result as string
}

export async function openExclusiveFile(
  root: string, name: string, mode: 'append' | 'positioned' = 'append',
): Promise<FileHandle> {
  return (await filesystemTask('journal.fs.open', { root, name, positioned: mode === 'positioned' })).handle!
}

export async function atomicWriteJson(root: string, targetName: string, value: unknown): Promise<void> {
  await filesystemTask('journal.fs.atomic', { root, name: targetName, windows: process.platform === 'win32' }, value)
}
