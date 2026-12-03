# Next.js Edge compatibility

The `edge-light` condition selects the TypeScript compatibility implementation. Cloudflare Workers select the precompiled Rust WASM implementation through `workerd`. The SDK preserves the same public imports in both cases.

## Next.js 16.4.5 probe

A disposable App Router project loaded the packed core package through its existing root and `/agent` imports. The probe used `export const runtime = 'edge'` and ran on loopback with no Next.js configuration. A temporary package change routed `edge-light` to a facade that imported the same WASM artifact used by workerd as `./sdk_bg.wasm?module`. The probe marked the facade entries as side-effectful so the bundle retained automatic initialization. [Vercel WASM loader documentation](https://vercel.com/docs/functions/runtimes/wasm)

The development runs used `next dev` and `next dev --webpack`. The production runs used `next build` and `next build --webpack`, then sent the same HTTP request to `next start`.

| Bundler | Edge development route | Optimized production route |
| --- | --- | --- |
| Next.js default Turbopack | HTTP 200 with the WASM backend and expected assembled text | Build passed. The same request returned HTTP 200 under `next start` |
| Next.js webpack | HTTP 200 with the WASM backend and expected assembled text | Build passed. The same request returned HTTP 200 under `next start` |

Both bundlers passed a precompiled module from a different JavaScript realm. `WebAssembly.Module.exports` recognized the module, while `instanceof WebAssembly.Module` returned false inside the Edge isolate. The default `wasm-bindgen` web initializer then tried to compile the already compiled object and threw `WebAssembly.Module(): Argument 0 must be a buffer source`. The probe bypassed that byte-compilation branch in the temporary facade's synchronous initializer and passed the imported module directly to `WebAssembly.Instance`.

## Compatibility limits

- Actual resolver probes found `edge-light`, `react-server`, and `browser` in both Next.js App Router Edge builds. The webpack build also supplied `webpack`. Neither supplied `next` or `turbopack`. The shared conditions also apply outside Next.js. For example, esbuild 0.28.1 with `edge-light` and `react-server` rejected the experimental package with `No loader is configured for ".wasm" files`.
- The full agent contract reached `AbortSignal.any is not a function` under both Next.js bundlers, including the original TypeScript SDK at `50bf150`. The SDK relies on native abort propagation for cancellation through parent and timeout signals. The Next.js Edge probe verified the precompiled binding and block assembly with the host APIs available in the isolate. The workerd suite verifies full streamed agent execution and cancellation.
- Next.js 16.4.5 emits an Edge runtime deprecation warning during the production build. [Next.js Edge runtime deprecation](https://nextjs.org/docs/messages/edge-runtime-deprecated)

## Abort propagation through host objects

The same Next.js 16.4.5 project ran the probe in its unmodified Edge runtime on loopback with Node 25.6.1.
Both `next dev` and `next dev --webpack` returned HTTP 200 with
`EdgeRuntime === 'edge-runtime'` and `typeof AbortSignal.any === 'undefined'`.
This smaller route reproduces the Request follower check. Open the route with and without
`?blocked` in either dev server.

```js
export const runtime = 'edge'

export function GET(request) {
  const parent = new AbortController()
  const reason = { kind: 'test' }
  const blocked = new URL(request.url).searchParams.has('blocked')
  let child
  let during
  parent.signal.addEventListener('abort', event => {
    during = child.aborted
    if (blocked) event.stopImmediatePropagation()
  })
  child = new Request(request.url, { signal: parent.signal }).signal
  parent.abort(reason)
  return Response.json({ during, after: child.aborted, exactReason: child.reason === reason })
}
```

- Ordinary Request followers and clones forwarded the same reason object. The first parent
  listener saw the child still active. An earlier listener that stopped propagation left
  both followers active after abort. Registering a later capture listener also missed the event.
- Request construction copied an already-aborted parent's reason by identity. An unblocked
  timeout propagated the original `TimeoutError` object. A two-parent composition using
  Request followers missed the blocked first abort and selected the later parent's reason.
- `EventTarget.addEventListener(..., { signal })` invoked its removal hook synchronously
  even after propagation stopped. The initial parent listener still saw an active dependent.
  When that listener synchronously aborted a second parent, the removal hooks ran in reverse
  abort order and the tested composition selected the nested reason. Explicitly removing the
  target listener before abort still invoked the removal hook again at parent abort.

The native Node control exposed the original reason and an aborted dependent inside the first
parent listener, then emitted the dependent event with the same reason after the nested abort.
The Request and listener-option probes fail that ordering and first-reason contract. The
installed Next Request implementation registers a public abort listener and uses a weak
finalizer to remove it when its controller is collected.
