import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { setFlagsFromString } from 'node:v8'

export function linuxRss(status) {
  const bytes = field => {
    const match = status.match(new RegExp('^' + field + ':\\s+(\\d+) kB$', 'm'))
    assert(match, 'Missing ' + field + ' in /proc/self/status')
    return Number(match[1]) * 1024
  }
  return { anonBytes: bytes('RssAnon'), fileBytes: bytes('RssFile') }
}

export function resident() {
  const rssBytes = process.memoryUsage.rss()
  if (process.platform !== 'linux') return { rssBytes }
  return { rssBytes, ...linuxRss(readFileSync('/proc/self/status', 'utf8')) }
}

// Observe the memories of the instances created by the SDK loader, including
// protocol modules. Keep this hook and V8 tracing out of timing processes.
export function memoryProbe(wasm) {
  const memories = new Set()
  if (wasm) {
    WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
      construct(target, args) {
        const instance = new target(...args)
        for (const value of Object.values(instance.exports)) {
          if (value instanceof WebAssembly.Memory) memories.add(value)
        }
        return instance
      },
    })
  }
  const linear = () => Array.from(memories).reduce((sum, memory) => sum + memory.buffer.byteLength, 0)
  const data = {}
  return {
    imported() {
      data.imported = resident()
      data.rssAfterImportBytes = data.imported.rssBytes
      if (wasm) data.wasmAfterImportBytes = linear()
    },
    begin() {
      // A forced collection may finish an incremental GC before doing its
      // own sweep. Start recording only once both have completed.
      globalThis.gc()
      setFlagsFromString('--trace-gc-nvp')
      data.rssBeforeRunsBytes = process.memoryUsage.rss()
    },
    finish() {
      data.rssAfterRunsBytes = process.memoryUsage.rss()
      data.rssGrowthBytes = data.rssAfterRunsBytes - data.rssBeforeRunsBytes
      if (wasm) {
        data.wasmMemoryBytes = linear()
        assert(data.wasmMemoryBytes > 0, 'WASM memory was not observed')
      }
      globalThis.gc()
      setFlagsFromString('--notrace-gc-nvp')
      // Parsing procfs allocates JS strings. Keep it outside the measured runs.
      data.finished = resident()
      return { ...data, peakRssBytes: process.resourceUsage().maxRSS * 1024 }
    },
  }
}
