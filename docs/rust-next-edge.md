# Next.js runtime compatibility

The `edge-light` condition selects the TypeScript compatibility implementation. Cloudflare Workers select the precompiled Rust WASM implementation through `workerd`. The SDK preserves the same public imports in both cases.

## Packed SDK regression check

CI installs the original TypeScript Core from `65bdc1d` and the candidate Core tarball into separate Next.js 16.4.5 consumers. It builds each with production Turbopack and webpack and serves both default Node and Edge App Router endpoints on loopback. The default Node endpoint passes the full shared Core contracts through the root and `/agent` imports. The candidate verifies WASM fallback in the install without a Native carrier. The Edge route verifies the `EdgeRuntime` host and public block projection, then runs the same contracts through the candidate's TypeScript backend. With Next's missing `AbortSignal.any`, the only accepted Edge contract failure is the matching `TypeError` on both SDKs. A host with the intrinsic must pass the full contract.

```sh
node scripts/test-packed-next-edge.mts /path/to/original-core.tgz /path/to/candidate-core.tgz
```

[Packed Next.js check](../scripts/test-packed-next-edge.mts) · [CI](../.github/workflows/ci.yml)

## Embedded WASM in default Node builds

The earlier Web glue kept the generated filesystem URL to `sdk_bg.wasm`. Next.js followed that URL from the Node fallback graph and tried to bundle a file the Web package did not ship. The private async initializer now decodes the same inline payload used by the public synchronous Web loader. Each of the eight Web runtimes ships one unchanged payload. The raw WASM assets and loader paths for workerd retain their previous filenames and bytes.

Production Turbopack and webpack probes on Next.js 16.4.5 and 16.5.0 ran the full Node contract with an installed Native carrier. Restarting the same builds without the carrier selected the WASM fallback and also passed. `serverExternalPackages` externalizing `@alvin0/ai-agent-sdk-core` was verified with the earlier bundles. [Next.js production and cancellation probes](/tmp/sdk-next-abort-contract-audit/report.md) · [Exact Web archive comparison](/tmp/sdk-refine-evidence/embedded-web-next/wasm-archive-delta.json)

The final Next.js 16.4.5 gate used the exact SDK archives and verified the default Node
route's full WASM contract under both bundlers, alongside the original Edge comparison.
Both workerd registries and Node, Deno, Chromium and workerd no-follow passed.
[Exact runtime results](/tmp/sdk-refine-evidence/edge-production-qa/embedded-web-next-node22/verification.md)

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

Next.js 16.4.5 and 16.5.0 production routes exposed a callable `any` on the foreign
constructor of the incoming Request signal. Its composite stayed active when passed
signals from the SDK's Edge realm, including the unblocked case. The Node route
preserved first-reason identity and dependent state during the initial abort listener.
[Production signal-realm probes](/tmp/sdk-next-abort-contract-audit/report.md)

Production builds with both bundlers also reproduced the listener-order failure
through `Request`, cloned requests, and `NextRequest`. A synthetic abort event
could settle a follower before the parent aborted and discard the later reason.
The Edge sandbox exposed no `node:events.addAbortListener`. The supported Node
control preserved the dependent state and exact first reason during the parent
listener.
[Direct production follower probes](/tmp/sdk-refine-evidence/edge-production-qa/next-edge-request-follower/verification.md)

The original TypeScript and packed Rust SDK reach the same first missing
intrinsic in `consumeModelStream` when it combines the parent and round
cancellation signals. In a separate probe, `createAgentRuntime` reports
`UNSUPPORTED_RUNTIME` during its feature check. Both entry points passed the
control with the intrinsic present.
[Source-mapped installed SDK probes](/tmp/sdk-refine-evidence/edge-production-qa/vite-wasm-leaves-next-cancellation/installed-source-results.jsonl)
