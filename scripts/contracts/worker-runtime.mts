import { spawn, type ChildProcess } from 'node:child_process'

/** Execute a fixture over loopback in one local workerd isolate. */
export async function runLocalWorker(
  wrangler: string, consumer: string, args: readonly string[] = [],
  inspect?: (origin: string) => Promise<void>,
): Promise<unknown> {
  const child = spawn(process.execPath, [wrangler,
    'dev', '--local', '--config', 'wrangler.jsonc', '--ip', '127.0.0.1',
    '--port', '0', '--inspector-port', '0', ...args,
  ], {
    cwd: consumer, env: { ...process.env, WRANGLER_SEND_METRICS: 'false' },
    windowsHide: true, stdio: ['ignore', 'pipe', 'pipe', 'ipc'],
  })
  let output = ''
  child.stdout?.on('data', chunk => { output = `${output}${String(chunk)}`.slice(-16_384) })
  child.stderr?.on('data', chunk => { output = `${output}${String(chunk)}`.slice(-16_384) })
  try {
    const port = await readyPort(child)
    const origin = `http://127.0.0.1:${port}`
    const response = await fetch(origin, { signal: AbortSignal.timeout(20_000) })
    if (!response.ok) throw new Error(`Worker fixture returned HTTP ${response.status}\n${await response.text()}`)
    const result: unknown = await response.json()
    await inspect?.(origin)
    return result
  } catch (error) {
    throw new Error(`Worker packed fixture failed\n${output}`, { cause: error })
  } finally {
    await stop(child)
  }
}

async function readyPort(child: ChildProcess): Promise<number> {
  return await new Promise((resolvePromise, reject) => {
    const finish = (error?: Error, port?: number) => {
      clearTimeout(timer)
      child.off('message', message)
      child.off('error', failed)
      child.off('exit', exited)
      if (error) reject(error)
      else resolvePromise(port!)
    }
    const failed = (error: Error) => finish(error)
    const exited = () => finish(new Error('wrangler exited before readiness'))
    const message = (raw: unknown) => {
      let value: { event?: unknown; ip?: unknown; port?: unknown }
      try { value = typeof raw === 'string' ? JSON.parse(raw) : raw as typeof value }
      catch { return }
      if (value?.event !== 'DEV_SERVER_READY') return
      if (value.ip !== '127.0.0.1' || typeof value.port !== 'number'
        || !Number.isInteger(value.port) || value.port < 1 || value.port > 65535) {
        finish(new Error('wrangler sent invalid readiness evidence'))
      } else finish(undefined, value.port)
    }
    const timer = setTimeout(() => finish(new Error('wrangler did not become ready within 20 seconds')), 20_000)
    child.on('message', message)
    child.once('error', failed)
    child.once('exit', exited)
  })
}

async function stop(child: ChildProcess): Promise<void> {
  if (child.exitCode !== null || child.signalCode !== null || child.pid === undefined) return
  await new Promise<void>((resolvePromise, reject) => {
    const finish = () => { clearTimeout(kill); clearTimeout(deadline); resolvePromise() }
    child.once('close', finish)
    const kill = setTimeout(() => child.kill('SIGKILL'), 5_000)
    const deadline = setTimeout(() => {
      child.off('close', finish)
      reject(new Error('wrangler did not close after SIGKILL'))
    }, 10_000)
    child.kill('SIGTERM')
  })
}
