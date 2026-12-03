import { randomUUID } from 'node:crypto'
import { constants } from 'node:fs'
import {
  chmod,
  lstat,
  mkdir,
  open,
  realpath,
  rename,
  unlink,
  type FileHandle,
} from 'node:fs/promises'
import { basename, dirname, join, resolve } from 'node:path'
import { NODE_OBSERVATION_ERROR_CODES, NodeObservationError } from './errors.ts'

function ioError(message: string, error: unknown): NodeObservationError {
  if (error instanceof NodeObservationError) return error
  return new NodeObservationError(NODE_OBSERVATION_ERROR_CODES.io, message, { cause: error })
}

export async function ensureSafeRoot(input: string): Promise<string> {
  if (typeof input !== 'string' || input.trim().length === 0) {
    throw new TypeError('observation journal rootDir must be explicit and non-empty')
  }
  const requestedRoot = resolve(input)
  try {
    await mkdir(requestedRoot, { recursive: true, mode: 0o700 })
    const requestedInfo = await lstat(requestedRoot)
    if (!requestedInfo.isDirectory() || requestedInfo.isSymbolicLink()) throw new NodeObservationError(
      NODE_OBSERVATION_ERROR_CODES.io, 'observation journal root must be a real directory',
    )
    // Host-configured roots may include an operating-system alias such as
    // macOS /var -> /private/var. Canonicalize that trusted boundary once,
    // while continuing to reject a symlink as the final root component.
    const root = await realpath(requestedRoot)
    const canonicalInfo = await lstat(root)
    if (!canonicalInfo.isDirectory() || canonicalInfo.isSymbolicLink()) throw new NodeObservationError(
      NODE_OBSERVATION_ERROR_CODES.io, 'observation journal root must resolve to a real directory',
    )
    await chmod(root, 0o700)
    return root
  } catch (error) {
    throw ioError('observation journal root validation failed', error)
  }
}

const NO_FOLLOW = 'O_NOFOLLOW' in constants ? constants.O_NOFOLLOW : 0
const exclusiveWriteModes = { append: constants.O_APPEND, positioned: 0 } as const

export async function openExclusiveFile(
  root: string, name: string, mode: keyof typeof exclusiveWriteModes = 'append',
): Promise<FileHandle> {
  if (basename(name) !== name || !/^[A-Za-z0-9._-]+$/.test(name)) {
    throw new TypeError('observation journal segment name is unsafe')
  }
  const path = join(root, name)
  try {
    const handle = await open(path, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL
      | exclusiveWriteModes[mode] | NO_FOLLOW, 0o600)
    try {
      const [opened, linked] = await Promise.all([handle.stat(), lstat(path)])
      if (!opened.isFile() || linked.isSymbolicLink() || opened.dev !== linked.dev || opened.ino !== linked.ino) {
        throw new NodeObservationError(
          NODE_OBSERVATION_ERROR_CODES.io, 'observation journal segment identity changed during open',
        )
      }
      await chmod(path, 0o600)
      return handle
    } catch (error) {
      await handle.close().catch(() => undefined)
      await unlink(path).catch(() => undefined)
      throw error
    }
  } catch (error) {
    throw ioError('observation journal segment open failed', error)
  }
}

export async function atomicWriteJson(root: string, targetName: string, value: unknown): Promise<void> {
  if (basename(targetName) !== targetName) throw new TypeError('atomic target name is unsafe')
  const temporary = `${targetName}.tmp-${randomUUID()}`
  const target = join(root, targetName)
  const handle = await openExclusiveFile(root, temporary)
  try {
    await handle.writeFile(JSON.stringify(value), 'utf8')
    await handle.sync()
  } finally {
    await handle.close()
  }
  try {
    await replaceFile(join(root, temporary), target)
    await syncDirectory(dirname(target))
  } catch (error) {
    await unlink(join(root, temporary)).catch(() => undefined)
    throw ioError('observation journal cursor commit failed', error)
  }
}

const RENAME_RETRY_DELAYS_MS = [10, 25, 50, 100, 200, 400] as const

// On Windows a rename over a file that another process (antivirus, the search
// indexer) briefly holds open fails with EPERM, EACCES or EBUSY. That is
// transient, so retry a bounded number of times before reporting the failure.
async function replaceFile(source: string, target: string): Promise<void> {
  for (const delay of [...RENAME_RETRY_DELAYS_MS, undefined]) {
    try {
      await rename(source, target)
      return
    } catch (error) {
      const code = typeof error === 'object' && error !== null ? Reflect.get(error, 'code') : undefined
      const transient = process.platform === 'win32' && (code === 'EPERM' || code === 'EACCES' || code === 'EBUSY')
      if (!transient || delay === undefined) throw error
      await new Promise(resolve => setTimeout(resolve, delay))
    }
  }
}

async function syncDirectory(directory: string): Promise<void> {
  let handle: FileHandle | undefined
  try {
    handle = await open(directory, constants.O_RDONLY)
    await handle.sync()
  } catch (error) {
    const code = typeof error === 'object' && error !== null ? Reflect.get(error, 'code') : undefined
    if (process.platform === 'win32' && (code === 'EISDIR' || code === 'EPERM' || code === 'EINVAL')) return
    throw error
  } finally {
    await handle?.close().catch(() => undefined)
  }
}
