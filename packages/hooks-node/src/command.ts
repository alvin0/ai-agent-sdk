import { execFile, spawn, type ChildProcess } from 'node:child_process'
import { join, resolve } from 'node:path'
import type { Readable } from 'node:stream'
import { StringDecoder } from 'node:string_decoder'
import type { HookEventName, HookHandler } from '@alvin0/ai-agent-sdk-core/agent'
import {
  exitTwoOutput, HookHandlerError, mapOutput, maxOutputBytes, parseObject, plainOutput, timeoutMs, wireJson,
  type HookTransportOptions,
} from './protocol.ts'

export type CommandHookOptions = HookTransportOptions & {
  /** Maximum retained bytes per stream. Overflow fails the handler unless it exits with code 2. */
  readonly maxOutputBytes?: number
} & (
  | { readonly command: string; readonly shell: true | 'bash' | 'powershell'; readonly args?: never }
  | { readonly command: string; readonly args?: readonly string[]; readonly shell?: false }
)

interface Invocation {
  readonly command: string
  readonly args: readonly string[]
  readonly shell: boolean
}
const closedStdinErrors = new Set(['EPIPE', 'EOF', 'ECONNRESET', 'ERR_STREAM_DESTROYED'])

function invocation(options: CommandHookOptions): Invocation {
  const { command, args, shell } = options
  if (shell === 'bash') return { command: 'bash', args: ['-c', command], shell: false }
  if (shell === 'powershell') {
    const executable = process.platform === 'win32' ? 'powershell.exe' : 'pwsh'
    // Exit with the native command's code, including the hook protocol's exit 2.
    return { command: executable, args: ['-NoProfile', '-NonInteractive', '-Command',
      '[Console]::OutputEncoding = $OutputEncoding = [System.Text.UTF8Encoding]::new($false)\n' +
      command + '\nif ($null -ne $LASTEXITCODE) { exit $LASTEXITCODE }'], shell: false }
  }
  return { command, args: args ?? [], shell: shell === true }
}

async function killTree(child: ChildProcess): Promise<void> {
  const pid = child.pid
  if (!pid) return
  if (process.platform === 'win32') {
    const systemRoot = process.env.SystemRoot
    const executable = systemRoot ? join(systemRoot, 'System32', 'taskkill.exe') : 'taskkill.exe'
    await new Promise<void>(done => {
      execFile(executable, ['/PID', String(pid), '/T', '/F'], { windowsHide: true, timeout: 5_000 }, error => {
        if (error) child.kill()
        done()
      })
    })
    return
  }
  try {
    process.kill(-pid, 'SIGKILL')
  } catch {
    child.kill()
  }
}

function commandEnv(cwd: string): NodeJS.ProcessEnv {
  const env = { ...process.env }
  if (process.platform === 'win32') {
    for (const name of Object.keys(env)) {
      if (name.toUpperCase() === 'HOOK_PROJECT_DIR') delete env[name]
    }
  }
  env.HOOK_PROJECT_DIR = cwd
  return env
}

function capture(stream: Readable, label: string, limit: number) {
  const chunks: Buffer[] = []
  let remaining = limit
  let overflow: string | undefined
  stream.on('data', (chunk: Buffer) => {
    if (chunk.length > remaining) overflow ??= `Command hook ${label} exceeded ${limit} bytes`
    if (remaining === 0) return
    const retained = chunk.subarray(0, remaining)
    chunks.push(retained)
    remaining -= retained.length
  })
  return {
    get overflow() { return overflow },
    text: () => {
      const bytes = Buffer.concat(chunks)
      // Leave a partial final character buffered when the capture limit cut it off.
      return overflow ? new StringDecoder('utf8').write(bytes) : bytes.toString('utf8')
    },
  }
}

function runCommand(
  { command, args, shell }: Invocation, cwd: string, payload: string,
  { signal, deadline, maxBytes }: { signal: AbortSignal; deadline: number; maxBytes: number },
): Promise<{ code: number; stdout: string; stderr: string }> {
  if (signal.aborted) return Promise.reject(new HookHandlerError('Command hook aborted', { cause: signal.reason }))
  return new Promise((resolveOutput, reject) => {
    const child = spawn(command, args, {
      cwd, shell, stdio: 'pipe', windowsHide: true, detached: process.platform !== 'win32',
      env: commandEnv(cwd),
    })
    const stdout = capture(child.stdout, 'stdout', maxBytes)
    const stderr = capture(child.stderr, 'stderr', maxBytes)
    const cleanup = (): void => {
      clearTimeout(timer)
      signal.removeEventListener('abort', abort)
    }
    let settled = false
    const fail = (message: string, cause?: unknown): void => {
      if (settled) return
      settled = true
      cleanup()
      void killTree(child).catch(error => { cause ??= error }).finally(() => {
        child.stdin.destroy()
        child.stdout.destroy()
        child.stderr.destroy()
        reject(new HookHandlerError(message, { cause }))
      })
    }
    const abort = (): void => { fail('Command hook aborted', signal.reason) }
    const timer = setTimeout(() => { fail(`Command hook timed out after ${deadline} ms`) }, deadline)
    signal.addEventListener('abort', abort, { once: true })

    child.on('error', error => { fail('Could not spawn command hook', error) })
    child.stdin.on('error', (error: NodeJS.ErrnoException) => {
      // A handler can exit without reading its input. Its exit status still applies.
      if (!closedStdinErrors.has(error.code ?? '')) {
        fail('Could not write hook input', error)
      }
    })
    child.on('close', (code, childSignal) => {
      if (settled) return
      if (code === null) {
        fail(`Command hook terminated by ${childSignal ?? 'an unknown signal'}`)
        return
      }
      settled = true
      cleanup()
      const overflow = stdout.overflow ?? stderr.overflow
      if (overflow && code !== 2) {
        reject(new HookHandlerError(overflow))
        return
      }
      resolveOutput({ code, stdout: stdout.text(), stderr: stderr.text() })
    })
    child.stdin.end(payload)
  })
}

export function commandHook<E extends HookEventName = HookEventName>(options: CommandHookOptions): HookHandler<E> {
  const deadline = timeoutMs(options.timeoutMs)
  const maxBytes = maxOutputBytes(options.maxOutputBytes)
  const cmd = invocation(options)
  return async input => {
    try {
      const cwd = resolve(options.projectDir ?? process.cwd())
      const { code, stdout, stderr } = await runCommand(cmd, cwd, wireJson(input, cwd), {
        signal: input.signal, deadline, maxBytes,
      })
      const reason = stderr.trim()
      if (code === 2) return exitTwoOutput(input.hookEventName, reason)
      if (code !== 0) throw new HookHandlerError(`Command hook exited with code ${code}${reason ? ': ' + reason : ''}`)
      const json = parseObject(stdout)
      if (json) return mapOutput(input.hookEventName, json, options.onDiagnostic)
      return plainOutput(input.hookEventName, stdout)
    } catch (error) {
      if (error instanceof HookHandlerError) throw error
      throw new HookHandlerError('Command hook failed', { cause: error })
    }
  }
}
