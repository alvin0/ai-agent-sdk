import { execFileSync, spawnSync } from 'node:child_process'
import { appendFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import {
  COPILOT_EDITOR_PLUGIN_VERSION,
  COPILOT_EDITOR_VERSION,
} from '../packages/provider-copilot/src/common/identity.ts'

const root = fileURLToPath(new URL('..', import.meta.url))
const benchmarkLog = new URL('../docs/evaluations/rust-migration-benchmarks.md', import.meta.url)
const defaultModel = 'gpt-6-luna'
const embeddingModel = 'text-embedding-3-small'
const provider = 'codex'
const timeoutMs = 60_000
const embeddingProvider = 'copilot'
const inputs = [
  'A puppy chased a ball in the park.',
  'A young dog ran after a ball in the park.',
  'A central bank announced new interest rates.',
  'The pianist rehearsed a concerto.',
  'Tomatoes ripen in late summer.',
  'The train stops at noon.',
  'Solar panels generate electricity.',
  'The librarian shelved the books.',
]

class BenchmarkError extends Error {}

function options() {
  const { values } = parseArgs({
    options: {
      iterations: { type: 'string', default: '3' },
      model: { type: 'string', default: defaultModel },
      backend: { type: 'string', default: 'auto' },
      out: { type: 'string' },
      'append-md': { type: 'boolean' },
    },
  })
  const iterations = Number(values.iterations)
  if (!/^\d+$/.test(values.iterations) || !Number.isSafeInteger(iterations) || iterations < 1) {
    throw new BenchmarkError('--iterations must be a positive integer.')
  }
  if (values.backend !== 'auto' && values.backend !== 'native' && values.backend !== 'wasm') {
    throw new BenchmarkError('--backend must be auto, native, or wasm.')
  }
  // Accept explicit later numbered GPT releases and reject aliases whose age
  // cannot be established from the model identifier.
  const release = /^gpt-([1-9]\d?)(?:\.([1-9]\d?))?(?:-[a-z0-9]+)*$/.exec(values.model)
  const laterRelease = release && (Number(release[1]) > 6 || (release[1] === '6' && release[2] !== undefined))
  if (values.model !== defaultModel && !laterRelease) {
    throw new BenchmarkError('--model must be gpt-6-luna or an explicitly newer numbered GPT release.')
  }
  return { ...values, iterations }
}

type Sample = {
  latencyMs: number
  firstTextDeltaMs?: number | null
  inputTokens?: number | null
  outputTokens?: number | null
  dimensions?: number | null
  cosine?: { paraphrases: number | null; unrelated: number | null }
  pass: boolean
  error?: string
}

const rounded = (value: number): number => Number(value.toFixed(2))

function median(values: number[]): number | null {
  values.sort((a, b) => a - b)
  const high = Math.floor(values.length / 2)
  const right = values[high]
  if (right === undefined) return null
  const left = values[high - 1] ?? right
  return rounded(values.length % 2 === 0 ? (left + right) / 2 : right)
}

function summarize(samples: Sample[]) {
  const metric = (key: keyof Sample) => median(samples.flatMap(sample => {
    const value = sample[key]
    return sample.pass && typeof value === 'number' ? [value] : []
  }))
  const passed = samples.filter(sample => sample.pass).length
  return {
    passed, failed: samples.length - passed,
    medianLatencyMs: metric('latencyMs'),
    medianFirstTextDeltaMs: metric('firstTextDeltaMs'),
    medianInputTokens: metric('inputTokens'),
    medianOutputTokens: metric('outputTokens'),
    dimensions: metric('dimensions'),
    totalInputTokens: totalTokens(samples, 'inputTokens'),
    totalOutputTokens: totalTokens(samples, 'outputTokens'),
  }
}

function totalTokens(samples: Sample[], key: 'inputTokens' | 'outputTokens'): number | null {
  const reported = samples.flatMap(sample => typeof sample[key] === 'number' ? [sample[key]] : [])
  return reported.length === 0 ? null : reported.reduce((total, value) => total + value, 0)
}

async function sample(run: (start: number) => Promise<Omit<Sample, 'latencyMs'>>): Promise<Sample> {
  const start = performance.now()
  try {
    return { ...await run(start), latencyMs: rounded(performance.now() - start) }
  } catch (error) {
    return { pass: false, latencyMs: rounded(performance.now() - start), error: safeFailure(error) }
  }
}

function safeFailure(error: unknown): string {
  // Provider errors may contain response bodies and authentication details.
  if (error instanceof BenchmarkError) return error.message
  if (error instanceof Error && (error.name === 'TimeoutError' || error.name === 'AbortError')) return 'Request timed out or was aborted.'
  if (error instanceof TypeError && error.message === 'fetch failed') return 'Network request failed.'
  return 'SDK operation failed.'
}

function cosine(left: readonly number[], right: readonly number[]): number | null {
  let dot = 0, leftNorm = 0, rightNorm = 0
  for (const [index, value] of left.entries()) {
    const other = right[index] ?? 0
    dot += value * other
    leftNorm += value * value
    rightNorm += other * other
  }
  const similarity = dot / (Math.sqrt(leftNorm) * Math.sqrt(rightNorm))
  return Number.isFinite(similarity) ? similarity : null
}

function checkEmbeddings(vectors: readonly (readonly number[] | undefined)[], reportedInput?: number) {
  const [first, second, third] = vectors
  const dimensions = Array.isArray(first) ? first.length : null
  const wellFormed = vectors.length === inputs.length && dimensions === 1536
    && vectors.every(vector => Array.isArray(vector) && vector.length === dimensions && vector.every(Number.isFinite))
  const paraphrases = wellFormed && first && second ? cosine(first, second) : null
  const unrelated = wellFormed && first && third ? cosine(first, third) : null
  const pass = paraphrases !== null && unrelated !== null && paraphrases > unrelated
  const inputTokens = typeof reportedInput === 'number' && Number.isSafeInteger(reportedInput) && reportedInput >= 0
    ? reportedInput : null
  return { dimensions, cosine: { paraphrases, unrelated }, inputTokens, pass,
    ...pass ? {} : { error: wellFormed ? 'Paraphrases failed the cosine similarity check.' : 'Expected eight indexed 1536-dimensional vectors.' } }
}

type Usage = { readonly inputTokens?: number; readonly outputTokens?: number }
function usageFields(usage: Usage) {
  return { inputTokens: usage.inputTokens ?? null, outputTokens: usage.outputTokens ?? null }
}

type ModelCall = { status: string; attempts: readonly { httpStatus?: number }[] }
function callFailure(report: ModelCall): string {
  const status = report.attempts.findLast(attempt => (attempt.httpStatus ?? 0) >= 400)?.httpStatus
  return status === undefined ? `Model call ended with SDK status ${report.status}.` : `Model call returned HTTP ${status}.`
}

function git(...args: string[]): string {
  return execFileSync('git', args, { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim()
}

async function detectBackend(load: () => Promise<{ rustRuntimeBackend: () => string | undefined }>) {
  try {
    return (await load()).rustRuntimeBackend() ?? 'typescript'
  } catch {
    return 'unknown'
  }
}

async function run(args: ReturnType<typeof options>) {
  // Load the same Node entry points an installed consumer would load. The
  // internal modules below expose the state initialized by these entry points.
  const { createAgentRuntime, createTextMessage, ModelRegistry, BlockAssembler } =
    await import('@alvin0/ai-agent-sdk-core')
  const { defineCredentialSource } = await import('@alvin0/ai-agent-sdk-core/provider')
  const { defineTool } = await import('@alvin0/ai-agent-sdk-core/tools')
  const { codexNodeAdapter, codexNodeProviderPlugin, fileCodexAuthStore, fileCodexCredentialStore } =
    await import('@alvin0/ai-agent-sdk-auth-node/codex')
  const { copilotLive, COPILOT_BASE_URL, copilotLiveHeaders, liveCopilotApiToken } =
    await import('../tests/helpers/copilot-live.ts')
  const { openAiEmbeddingPlugin } = await import('@alvin0/ai-agent-sdk-provider-openai')
  const backend = {
    requested: args.backend,
    core: await detectBackend(() => import('../packages/core/dist/internal/rust-runtime/index.js')),
    responses: await detectBackend(() => import('../packages/protocol-responses/dist/internal/rust-runtime/index.js')),
  }
  const stream: Sample[] = [], agent: Sample[] = [], embedding: Sample[] = [], endpointControl: Sample[] = []
  const authOptions = { cwd: process.cwd(), env: process.env }
  const authStore = fileCodexAuthStore(undefined, authOptions)
  const missing = [
    ...((await authStore.read())?.tokens ? [] : ['Codex']),
    ...(copilotLive ? [] : ['Copilot']),
  ]
  const skipped = missing.length > 0 ? `Missing ${missing.join(' and ')} credentials. Sign in with the corresponding provider login command.` : null

  if (skipped) console.error(skipped)
  else {
    if (args.backend !== 'auto' && [backend.core, backend.responses].some(
      detected => detected !== 'unknown' && detected !== args.backend,
    )) {
      throw new BenchmarkError(`Requested ${args.backend}; SDK selected core=${backend.core}, responses=${backend.responses}.`)
    }
    const model = args.model
    const registry = new ModelRegistry()
    registry.registerAdapter([provider], codexNodeAdapter({ authStore }))
    let embeddingToken: Awaited<ReturnType<typeof liveCopilotApiToken>> | undefined
    const runtime = await createAgentRuntime({
      defaultProvider: provider,
      providers: [codexNodeProviderPlugin({
        authStore: fileCodexCredentialStore(undefined, authOptions), defaultModel: model,
      }), openAiEmbeddingPlugin({
        id: embeddingProvider,
        baseUrl: COPILOT_BASE_URL,
        apiKey: defineCredentialSource({
          id: 'benchmark-copilot-api-token',
          resolve() {
            if (embeddingToken === undefined) throw new BenchmarkError('Copilot API token is unavailable.')
            return embeddingToken.token
          },
        }),
        headers: {
          'editor-version': COPILOT_EDITOR_VERSION,
          'editor-plugin-version': COPILOT_EDITOR_PLUGIN_VERSION,
        },
        retryPolicy: { mode: 'normal', maxRetries: 0 },
      })],
    })
    try {
      const embedder = runtime.embeddingModel({ provider: embeddingProvider, model: embeddingModel })
      for (let i = 0; i < args.iterations; i++) {
        stream.push(await sample(async start => {
          let firstTextDeltaMs = null
          const assembler = new BlockAssembler()
          const handle = registry.stream({
            provider, model,
            messages: [createTextMessage('What colour is a clear midday sky? Answer with one lowercase English word and no punctuation.')],
            signal: AbortSignal.timeout(timeoutMs),
          })
          for await (const chunk of handle) {
            if (chunk.type === 'text-delta' && chunk.text) firstTextDeltaMs ??= rounded(performance.now() - start)
            assembler.push(chunk)
          }
          const report = await handle.report
          const text = assembler.message({ kind: 'model', provider, model }).content
            .flatMap(block => block.type === 'text' ? [block.text] : []).join('')
          const pass = report.status === 'success' && firstTextDeltaMs !== null && text.trim() === 'blue'
          return { firstTextDeltaMs, ...usageFields(report.reported), pass,
            ...pass ? {} : { error: report.status === 'success' ? 'Expected streamed answer blue.' : callFailure(report) } }
        }))

        agent.push(await sample(async start => {
          let firstTextDeltaMs = null
          let toolCalls = 0
          let correctCalls = 0
          const tool = defineTool({
            name: 'add',
            description: 'Add two integers and return their sum.',
            parameters: {
              type: 'object',
              properties: { a: { type: 'integer' }, b: { type: 'integer' } },
              required: ['a', 'b'], additionalProperties: false,
            },
            execute(input) {
              const { a, b } = input as { a: number; b: number }
              toolCalls++
              if ((a === 17 && b === 25) || (a === 25 && b === 17)) correctCalls++
              return { sum: a + b }
            },
          })
          const session = runtime.agent({
            id: 'benchmark-add', model: { provider, id: model }, mode: 'basic', maxTurns: 3,
            instructions: 'Call add exactly once with the two requested integers. After receiving the tool result, output exactly RESULT=<sum>.',
            compaction: false, tools: [tool],
          }).createSession()
          try {
            const result = await session.run('Use add to add 17 and 25 and report the result.', {
              signal: AbortSignal.timeout(timeoutMs),
              onEvent(event) {
                if ((event.type === 'assistant-delta' || event.type === 'commentary-delta') && event.text) {
                  firstTextDeltaMs ??= rounded(performance.now() - start)
                }
              },
            })
            const failedCall = result.report.modelCalls.find(call => call.status !== 'success')
            const pass = result.completed && result.report.status === 'success' && firstTextDeltaMs !== null
              && toolCalls === 1 && correctCalls === 1 && result.text.trim() === 'RESULT=42'
            return { firstTextDeltaMs, ...usageFields(result.report.usage.reported), pass,
              ...pass ? {} : { error: failedCall ? callFailure(failedCall) : 'Expected one completed add call and streamed answer RESULT=42.' } }
          } finally {
            await session.close()
          }
        }))

        // Share one exchange per pair and keep authentication outside both timings.
        const exchange = await sample(async () => {
          embeddingToken = await liveCopilotApiToken(AbortSignal.timeout(timeoutMs))
          return { pass: true }
        })
        const token = embeddingToken
        if (token === undefined) {
          embedding.push(exchange)
          endpointControl.push(exchange)
          continue
        }
        embedding.push(await sample(async () => {
          const result = await embedder.embedMany({
            values: inputs, purpose: 'retrieval-document', signal: AbortSignal.timeout(timeoutMs),
          })
          if (result.usage.batches !== 1 || result.usage.providerAttempts !== 1) {
            throw new BenchmarkError('Expected one SDK embedding batch and one provider attempt.')
          }
          return checkEmbeddings(result.embeddings, result.usage.tokens?.inputTokens)
        }))
        embeddingToken = undefined
        endpointControl.push(await sample(async () => {
          const signal = AbortSignal.timeout(timeoutMs)
          const response = await fetch(new URL('/embeddings', COPILOT_BASE_URL), {
            method: 'POST', headers: copilotLiveHeaders(token), redirect: 'error', signal,
            body: JSON.stringify({ model: embeddingModel, input: inputs, encoding_format: 'float' }),
          })
          if (!response.ok) {
            await response.body?.cancel()
            throw new BenchmarkError(`Copilot embeddings returned HTTP ${response.status}.`)
          }
          const body = await response.json() as {
            data?: { index: number; embedding: number[] }[]
            usage?: { prompt_tokens?: number }
          }
          const vectors = new Map(Array.isArray(body.data) ? body.data.map(item => [item.index, item.embedding]) : [])
          if (body.data?.length !== inputs.length || vectors.size !== inputs.length) {
            throw new BenchmarkError('Expected eight indexed endpoint control vectors.')
          }
          return checkEmbeddings(inputs.map((_, index) => vectors.get(index)), body.usage?.prompt_tokens)
        }))
      }
    } finally {
      await runtime.close()
    }
  }

  return {
    date: new Date().toISOString(), git: { sha: git('rev-parse', '--short', 'HEAD'), dirty: git('status', '--porcelain') !== '' },
    backend, iterations: args.iterations, skipped,
    generation: { provider, model: args.model, stream, agent },
    embedding: {
      provider: embeddingProvider, model: embeddingModel, batchSize: inputs.length,
      surface: 'SDK runtime embedMany', samples: embedding,
      endpointControl: { surface: 'raw HTTP endpoint control', samples: endpointControl },
    },
    summary: { stream: summarize(stream), agent: summarize(agent), embedding: summarize(embedding), endpointControl: summarize(endpointControl) },
  }
}

type Report = Awaited<ReturnType<typeof run>>

function appendMarkdown(report: Report) {
  const header = `# Rust migration live benchmarks

Times are medians in milliseconds across passing iterations. Stream and agent times are first text delta / total. Tokens are median input / output for generation and median input for SDK embedding. Passes are shown as passing / attempted. Dashes indicate unavailable measurements.

## SDK embedding and endpoint control

Each iteration embeds the same eight inputs through the SDK runtime and one raw HTTP control request. Both timings exclude the shared Copilot token exchange.

| Date (UTC) | Git | Requested backend | Core / Responses | Generation model | Stream ms | Stream tokens | Stream passes | Agent ms | Agent tokens | Agent passes | SDK embedding ms | Endpoint control ms | SDK embedding tokens | Dimensions | SDK embedding passes | Endpoint control passes | Status |
| --- | --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
`
  const { stream, agent, embedding, endpointControl } = report.summary
  const show = (value: number | null) => value ?? '—'
  const times = (item: typeof stream) => `${show(item.medianFirstTextDeltaMs)} / ${show(item.medianLatencyMs)}`
  const tokens = (item: typeof stream) => `${show(item.medianInputTokens)} / ${show(item.medianOutputTokens)}`
  const passes = (item: typeof stream) => `${item.passed} / ${item.passed + item.failed}`
  const status = report.skipped ?? (Object.values(report.summary).some(item => item.failed) ? 'Failed checks' : 'Passed')
  const row = [
    report.date, `${report.git.sha}${report.git.dirty ? ' (dirty)' : ''}`, report.backend.requested,
    `${report.backend.core} / ${report.backend.responses}`, report.generation.model,
    times(stream), tokens(stream), passes(stream), times(agent), tokens(agent), passes(agent),
    show(embedding.medianLatencyMs), show(endpointControl.medianLatencyMs), show(embedding.medianInputTokens),
    show(embedding.dimensions), passes(embedding), passes(endpointControl), status,
  ]
  try { writeFileSync(benchmarkLog, header, { flag: 'wx' }) }
  catch (error) { if ((error as NodeJS.ErrnoException).code !== 'EEXIST') throw error }
  appendFileSync(benchmarkLog, `| ${row.join(' | ')} |\n`)
}

try {
  const args = options()
  // --no-addons makes the normal Node carrier use its embedded WASM fallback.
  if (args.backend === 'wasm' && !process.execArgv.includes('--no-addons')) {
    const child = spawnSync(process.execPath, [...process.execArgv, '--no-addons', ...process.argv.slice(1)], { stdio: 'inherit' })
    if (child.status === null) throw new BenchmarkError('Could not run the benchmark with native addons disabled.')
    process.exitCode = child.status
  } else {
    const report = await run(args)
    const json = JSON.stringify(report, null, 2) + '\n'
    if (args.out === undefined) process.stdout.write(json)
    else writeFileSync(args.out, json)
    if (args['append-md']) appendMarkdown(report)
    process.exitCode = report.skipped ? 2 : Object.values(report.summary).some(item => item.failed) ? 1 : 0
  }
} catch (error) {
  console.error(safeFailure(error))
  process.exitCode = 1
}
