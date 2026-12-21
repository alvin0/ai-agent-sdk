# @alvin0/ai-agent-sdk-provider-http

Runtime: **Universal** (Edge/Worker, browser, Deno, Bun, and Node).

```sh
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-provider-http
```

Universal fetch/SSE transport, configurable HTTP providers, resource bounds, and physical provider-attempt accounting. Credentials are supplied explicitly; this package never reads environment variables or files.

```ts
import { createRuntimeHttpProvider } from '@alvin0/ai-agent-sdk-provider-http'

const adapter = createRuntimeHttpProvider({ protocol, baseUrl, auth })
```

Composition: `provider-author.adapter`. Lifecycle: `inert-value`; a provider
author registers the adapter transactionally from its plugin setup callback.

The SSE parser runs in the Core Rust runtime. This package retains the workspace pin for exact `eventsource-parser@4.1.0`. The
pre-1.0 owned-parser qualification retained that pin because the candidate failed
the mandatory throughput gate. The retention rule, its release gates, and the
review expiry are recorded in the workspace dependency policy.
