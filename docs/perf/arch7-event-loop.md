# Measuring actual event-loop turns

I measured the current Node 24 thread's libuv iteration number before and after each operation. Reading the counter installs no handles. A scheduled sentinel or a recurring immediate would change polling and distort the retry timings.

## Reproducing the profile shape

The probe uses the same synchronous N-API primitive as `rust/native/src/js_glue/raw.rs`. The callback passed to `then` is native. It calls the function supplied as the fulfillment value, on the same thread. Save this as `loop.c` in a scratch directory.

```c
#include <node_api.h>
#include <uv.h>

static napi_value count(napi_env env, napi_callback_info info) {
    uv_loop_t *loop;
    uv_metrics_t metrics;
    napi_value result;
    if (napi_get_uv_event_loop(env, &loop) != napi_ok || uv_metrics_info(loop, &metrics)) {
        napi_throw_error(env, NULL, "libuv counter unavailable");
        return NULL;
    }
    napi_create_double(env, metrics.loop_count, &result);
    return result;
}
static napi_value call(napi_env env, napi_callback_info info) {
    napi_value function, receiver, result;
    size_t n = 1;
    napi_get_cb_info(env, info, &n, &function, &receiver, NULL);
    if (napi_call_function(env, receiver, function, 0, NULL, &result) != napi_ok) return NULL;
    return result;
}
NAPI_MODULE_INIT() {
    napi_value function;
    napi_create_function(env, "count", 5, count, NULL, &function);
    napi_set_named_property(env, exports, "count", function);
    napi_create_function(env, "call", 4, call, NULL, &function);
    napi_set_named_property(env, exports, "call", function);
    return exports;
}
```

Save the following as `repro.cjs`.

```js
const {call, count} = require('./loop.node')
let sink = 1
function leaf() {
  for (let i = 0; i < 100000; i++) sink = Math.sin(sink + i)
}
async function test() {
  const start = count()
  for (let i = 0; i < 400; i++) await Promise.resolve(leaf).then(call)
  console.log(sink, count() - start)
  await new Promise(setImmediate)
  console.log(count() - start)
}
test()
```

On Linux with the Node headers installed next to the binary, run the following in that directory.

```sh
cc -shared -fPIC -I"$(dirname "$(command -v node)")/../include/node" loop.c -o loop.node
node --cpu-prof --cpu-prof-interval=200 repro.cjs
```

On this machine the first loop crossed **zero** libuv iterations and the immediate control crossed one. The CPU profile contained 4,330 leaf samples directly under `(root)` and 37 under another leaf frame. A missing JS parent cannot establish a libuv wakeup. The SDK observes a promise via `Promise.resolve(...).then(...)` in the native glue. The Rust job polls synchronously on settlement. Explicit cooperative checkpoints use the FIFO microtask in `rust/core/src/js_glue/promise/turns.rs`. I found no threadsafe-function or async-work scheduling on this path.

## Measurement protocol

* The program probe uses the public P1 cold `programTurn` workload. Each measurement includes fresh definitions, four child calls, both adapter requests and the consumer's early return on turn-end. It runs 100 warmups and 110 measurements with a result check outside each bracket.
* For Copilot I bracketed the first P51 property in `tests/unit/copilot-attempts.spec.ts` from immediately before constructing the seeded random source through the last assertion in each seed. All assertions remained in place. I used the built TS core and provider for 65bdc1d and forced the candidate bindings with the usual runtime setup. The transport was the test spy. Output was accumulated in memory and written once per suite. No provider was contacted.
* One separate run counted callback entries via `async_hooks`. I recorded non-Promise types by async ID at init and counted before callbacks during each bracket. The residual count includes Promise reactions and any callbacks whose initialization preceded the hook. It is not a count of allocated promises. A separate stack capture identified the actual timers. The TS stack led to `cancellableDelay` in `runtime/with-retry.ts`. Both SDK lanes led to `waitForTimer` in `internal/rust-host/host.ts`.
* Wall timing excludes the async hook. The libuv iteration deltas include background runner activity while a seed is suspended. Timer callback counts are a more specific measure of retry behavior. Even a passed timer can share a loop iteration with other callbacks.
* P1 runs unmodified with digest equality. The adjacent comparison uses both release builds in the same process and alternates load order. No GC calls or scheduler yields were added.
