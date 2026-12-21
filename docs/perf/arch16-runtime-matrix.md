# Arch16 runtime compatibility

Revision `2325a413` on Linux x64 glibc. These are packed consumer and local runtime checks. The [performance baseline](arch16-provider-inventory.md#arch16-release-baseline) has separate timing windows. No live provider calls or system package installations were used.

## Artifact provenance

A preflight pack of the existing worktree failed to boot the multi-package worker. The first failing import was sandbox `exec-types.ts:24` calling `requireSandboxRuntime`. The checked-out sandbox Edge glue exposed three old exports, including `sandboxGrantPlan`, and lacked `sandboxCall`, `sandboxJsBridge` and `sandboxResources` required by the built loader. The old Node manifests for A2A, MCP and sandbox also specified ABI 1. A successful preflight Next.js run used only core and did not cover this failure.

The old core binaries were from the wire build preceding the integrated team-memory changes. To keep every reported lane on the requested release, the final checks used the following steps.

1. Build native and core WASM serially with `node scripts/build-rust-artifacts.mts --native-only` and `node scripts/build-rust-artifacts.mts --wasm-only core`. Reuse the staged release companion modules.
2. Stage the revision's workspace files in scratch with installed dependencies and existing companion distribution trees. Run the core package build and `node scripts/setup-rust-runtime.mts <slug>` for each companion to populate the packable entry points. This isolates generated files from the tracked worktree. The expected native ABIs for A2A, MCP and sandbox are 907, 904 and 906.
3. Pack the nine current CI packages, Linux x64 GNU native carrier and original TS core and four protocols using separate archive directories. Both SDK generations use 0.1.19. A version string alone cannot distinguish them.

## Environment

Node 24.13.0, pnpm 11.25.0, Bun 1.3.14, Deno 2.9.6, Playwright 1.62.1, Wrangler 4.127.1 and Next.js 16.4.5. Deno was absent from PATH. The release gate's existing binary was selected with `AI_AGENT_SDK_DENO_BIN=/tmp/integ12-logs/deno/deno`.
Google Chrome 152.0.7977.75 supplied Chromium. No check here establishes Firefox, WebKit, hosted Cloudflare, Vercel, Windows, macOS, musl or ARM behavior. No system package installation was needed.

SHA-256 for the measurements and checks

| Artifact | Digest |
|---|---|
| Native release carrier payload | `a9c1b3da6e6b1901cbc4b0f9d732c7e20de3eaafbe7af33e33e43efad53f9c40` |
| Core wasm-release payload | `e4e83d508811a22fe83f373673d8c35cafca4821669760b593896715af7f8021` |
| Core candidate tarball | `b5145ef59b56f71628f0048ac502d0909aba7c6e37aa4d05065612631ed03d64` |
| Core TS tarball | `6a6a766fea8c187197eca379c37a4726fc414b190443bcdee01a06e34c0475f7` |

The initial scratch pnpm task runner rejected a symlinked workspace dependency directory before starting tests. A separate offline install with frozen lockfile and scripts disabled fixed that setup. The original workspace's dependency links were restored by the same frozen install. Only executions that entered the fixtures appear below.

## Runtime evidence

A zero exit means the stated checks ran to completion. A runtime can have passing consumer checks and a failing strict matrix. The two groups are separated so that failures do not disappear behind the smoke results.

| Consumer or runtime | Result | Evidence and scope |
|---|---|---|
| Node native carrier | Pass | `node scripts/test-native-carrier.mts <carrier-dir>` exited 0. ABI handshake, driver, four translators, A2A stream, MCP catalog and sandbox calls ran. The native public matrix passed core and all four protocols before the A2A probe failed. |
| Web standards and Deno | Pass for the isolated core smoke | In the strict core check, both standards executions and both `deno run --cached-only` executions returned successfully, with and without finalizers. Deno required the web entry and WASM, allowed consumer reads and denied net, environment, FFI, execution and writes. The command later failed at Bun. |
| Bun | Fail on native core | Lone-surrogate projection mismatch. All four strict protocol scripts reached the later missing-runtime assertion, after their Bun positive checks. |
| Chromium | Pass | `pnpm test:browser` exited 0 on observability recovery. The portable core smoke also passed in Chromium, including the atob fallback. |
| workerd | Pass | `node scripts/test-packed-worker-matrix.mts --tarballs <current>` exited 0 with Wrangler local, legacy and new module registries. Seven WASM packages, one Rust session, streamed HTTP tool result and client cancellation. |
| Next.js production, Turbopack | Pass with capability limitation | `node scripts/test-packed-next-edge.mts <TS-core> <current-core>` exited 0. Node contracts, Edge WASM block projection and Rust run engine passed. |
| Next.js production, webpack | Pass with the same limitation | Same command. Both Edge bundles reported `missing-abort-signal-any`, the expected limitation shared with TS. Full Edge contracts depending on that primitive did not run. |

## Package checks

The strict checks follow `.github/workflows/ci.yml` with current SDK archives, the native carrier and original TS archives. Paths below are relative to `scripts/` unless marked otherwise.

| Check | Exit | Observed outcome |
|---|---:|---|
| `test-packed-native-sdk.mts` | 1 | A2A dispatch counter after positive native core and protocol results |
| `test-packed-companions.mts` | 1 | Same counter in the first native A2A fixture with original core |
| Core `test:pack <carrier> --sdk-archives <current> --deno` | 1 | Bun native after portable and Node checks |
| Four protocol `test:pack` commands with native carrier, SDK archives and original core and protocol | 1 each | Responses, Chat Completions, Anthropic Messages and Gemini Interactions all failed the missing-runtime assertion |
| Same four with SDK archives and original archives, omitting the native flag | 0 for three, 1 for Responses | Current wire with original TS core reached the next assertion in all four. Responses failed on **original protocol plus original core** at `test-packed-protocol.mts:162` with the phase, getter order or Unicode assertion. The other three completed mixed-version, browser and worker checks. |
| `pnpm test:edge` | 0 | Core, HTTP provider, MCP, observability-otel and the no-follow matrix (Node, Deno, Chromium and workerd) |
| `pnpm test:node` | 0 | Ten packed fixtures including sandbox, sandbox-node, auth, MCP client and server, skills, instructions, hooks, QuickJS and observability |
| `pnpm test:pack` | 1 | All 32 publint and 32 type checks passed. The sequential runtime sweep passed core, sandbox, A2A, decision-adapter, hooks-node and instructions-node before MCP server failed in Chromium. |
| Individual `test:pack` commands for the 13 remaining packages | 0 each | Observability-fetch, four protocols, provider-anthropic, antigravity, codex, copilot, gemini, openai, typesafe and testkit. The standard provider checks use current packages. |

Combining the default individual package checks, 30 of 31 passed. This counts a package once, including the edge, browser and Node group runs. `code-mode` has no standalone `test:pack` script. The strict native and mixed-version matrices above are additional checks.

## Failure isolation

**Bun native.** In `packages/core/fixtures/shared/block-projection.js:14–22` the input at index 5 is a lone low surrogate (`\udc36`). Bun with the native carrier returned the empty string. The adjacent high surrogate and BOM plus non-breaking space survived. Native Node passed the same contract before the Bun assertion. This stops the strict command before its later checks.

**No runtime.** In `scripts/test-packed-protocol.mts:119–132` the native and WASM positive cases run first. When Node is launched with `--no-experimental-require-module` and no carrier, the test expects a protocol-specific ModelError. Instead the core runtime guard throws first. This leaves carrier skew and the subsequent mixed-version cases unverified by that command. The separate portable reruns below omit the native flag to enter `testOriginalCore`.

**Companion dispatch counter.** Both public native and mixed companion commands stop because the A2A fixture calls `A2AStream.prototype.event` zero times. The reducer is now called inside Rust at `rust/core/src/js_glue/a2a_executor/linked/surface_stream.rs:18`. A scratch-only diagnostic observed `a2aLinkJs` instead of the old prototype, with the same public fixture and assertions. It counted 91 dispatches for each of Node and Bun on both backends with original core. This proves bridge use, not one reducer call per event. With current core the supplemental native public test passed, including MCP and sandbox (two calls each). Official results remain failures.

**Independent mixed-peer failures.** A separate diagnostic ran the companion checks individually after failures, observing the same bridge. With no runtime, A2A throws synchronously from `createA2AAgentLink` before the fixture's rejection handler can attach. With TS core, current MCP failed the public fixture in both Node and Bun on both backends. On native Node the visible failure is at `closeWithReport`. The companion looks for a symbol on `ModelAdapter` that TS core does not supply (`rust/core/src/js_glue/mcp/surface.rs:71–96`). The same MCP fixture passed with the current core on both backends. Standalone sandbox also passed for both runtimes and backends without a core peer. Prioritize the missing MCP peer capability and the public error contracts separately from updating the A2A test instrumentation.

**MCP server browser.** Standards and type checks completed. The official browser consumer reported `tool definition is invalid` and timed out waiting for initialization. The import map in `packages/mcp-server/fixtures/browser/index.html` points both core entries at internal `dist/` files that skip runtime installation. A diagnostic changed only those two URLs to `dist-web/` in the temporary consumer. The fixture then passed including workerd. Use public package entry points in the browser harness before attributing this to MCP tool validation. No fixture or SDK source changed in the snapshot.

## Arch16w3 packed failure investigation

The preceding tables are the original observations. This section separates test expectations, runtime compatibility and packaging defects. The checks below exercise offline fixtures. No timing samples were taken.

### Reproduction

I used a separate clean tree of `61fbcf43` (int30d), a frozen dependency install, and the fresh release-gate artifacts. I checked all 2,474 Rust, Cargo and artifact-build input files against the commit's blob hashes and staged each module only after its build completed. The package build, CLI build and nine current archives follow `.github/workflows/ci.yml`. The comparison archives are Core and four protocols built from TS 0.1.19 at `65bdc1d4`. Node was 24.13.0, pnpm 11.25.0 and Deno 2.9.6. I installed the CI-pinned Bun 1.4.4 under a temporary npm prefix and kept 1.3.14 for the separate host reproduction. No system packages changed.

### Verdicts

**A2A dispatch evidence — expectation drift.** Both scripts stage the same `companion-evidence.mjs`. The assertion requires more than zero calls. The actual count on `A2AStream.prototype.event` was zero despite the public policy fixture passing. At `d606727b^`, `packages/a2a/src/client/stream.ts:58` called that JS method. At `d606727b` the JS caller disappeared, but Rust still used `js.call(reducer, "event", ...)`. That call was present at `aaababfb`. Integration 7 (`3883dcde`, before int24) replaced it with `reducer.borrow_mut().event(size)` inside Rust at `rust/core/src/js_glue/a2a_executor/linked/surface_stream.rs`. Instrumenting every link call would also count setup. The replacement wraps the reader's admission callback on the plan from `a2aLinkJs` and forwards each event to the real reducer. The public fixture still checks the policy outcomes. The revised probe reported 15 admissions in the native control.

**Bun projection — host conversion bug, version dependent.** A minimal C addon used `napi_get_value_string_utf8` first with a null buffer and then with 100 bytes available. The same inputs passed through `napi_get_value_string_utf16` and `napi_create_string_utf16` unchanged. A second probe pushed one text delta into the native block assembler and inspected `textBlocks()[0].block.text`.

| Input as UTF-16 | Node and Bun 1.4.4 UTF-8 size / written | Bun 1.3.14 size / written | Unpatched 1.3.14 projection |
|---|---:|---:|---|
| DC36 | 3 / 3 | 2 / 3 | empty |
| D83D | 3 / 3 | 2 / 0 | empty |
| 0061 DC36 | 4 / 4 | 3 / 4 | only 0061 |

The fault precedes the Rust codec. On 1.3.14 the retained batch-29 carrier used for the int24a control and the int30d carrier both lose the lone surrogate. Both preserve it on 1.4.4. The original TS package passes on 1.3.14. A scratch UTF-16 fallback recovered both surrogates on 1.3.14, but its fast path still required a check on ordinary string reads. I dropped it. **Bun below 1.4.4 is unsupported for lone surrogates on the native path.** Use the CI version. The stock int30d core carrier passed the strict packed matrix on Bun 1.4.4. The shared projection fixture also checks prefixes, reversed surrogates and a valid pair.

**Four missing-runtime assertions — real error path bug.** `scripts/test-packed-protocol.mts:testStrictLocal` checks working WASM, Node native and Bun native first. The negative child uses the standards installation **without** a carrier and `--no-experimental-require-module`. Each protocol selected the right diagnostic, but constructing its `ModelError` called `requireRustRuntime()` on the missing Core and replaced it with a generic Core error. Companion ABI values 907, 904 and 906 are the declared A2A, MCP and sandbox versions. No protocol guard consults them. When Core is absent, the fix permits only the mandatory nonempty message and code without options. With a runtime, or any options, the Rust validator remains authoritative. A focused test checks the error class, frozen failure, no required lookup and refusal to bypass validation for options.

**Responses original pair — fixture regression and a real current getter mismatch.** At `test-packed-protocol.mts:162`, the consumer loads the fixture from the current checkout even when both packages are original. The TS pair emitted exactly the expected JSON, including phase boundaries, tool arguments and lone surrogates. It read `a-phase/a-phase/a-phase/a-text/b-phase/b-phase/b-phase/b-phase/b-text`. This is the original assertion at `d606727b^`. Commit `d606727b` replaced it with `a-phase/a-text/b-phase/b-text` to match a JSON traversal. The older package has no corresponding wire bug. The first phase guard, conditional comparison, assignment guard and assignment in the original `appendContent` explain the extra reads. I restored one exact trace for all pairings and captured text fields in that order before encoding cold messages. Rust still assembles the output. The restored fixture passed directly against both original archives.

**Mixed MCP peer — documented and enforced.** [Core ownership audit, lines 116–122](../rust-core-ownership-audit.md#L116-L122) explicitly includes MCP and A2A with TS Core `65bdc1d` in the published `^0.1.19` range. [CI, lines 197–198](../../.github/workflows/ci.yml#L197-L198) passes the original Core archive to [test-packed-companions.mts](../../scripts/test-packed-companions.mts), whose first consumer installs A2A and MCP with that exact peer and runs Node and Bun on native and WASM. Changing the expected peer would remove coverage of a supported combination.

**Additional failures revealed by isolation.** The A2A factory lost its asynchronous failure contract when the bridge was unavailable. Its forwarding entry now converts synchronous throws into promise rejections and returns successful promises directly. Original TS Core does not publish the two private integration and task host symbols used by current MCP. When those capabilities are absent, MCP now uses the same Rust integration policy and executor locally with only registered callbacks and cancellable sleeps. The matched Core path remains in place. The MCP server Chromium failure was fixture setup. Both browser import-map entries bypassed Core's runtime installer. They now use the web entries.

### MCP compatibility cost

Release `sdk_bg.wasm` file bytes from the same `--wasm-only mcp` build settings, without compression. The working CI control was the freshly built standalone module. I retained only the last compatibility variant.

| Build | Bytes | Added vs original build |
|---|---:|---:|
| int30d, no support for TS peer integration and tasks | 673,614 | 0 |
| Link the full shared executor, timer and Core leaf dispatcher | 2,190,583 | 1,516,969 |
| Call the integration policy directly | 2,021,991 | 1,348,377 |
| Also guard effects inside the async task | 1,982,265 | 1,308,651 |
| Select the callback and sleep path before constructing the future | 799,009 | 125,395 |

The full dispatcher pulled in unrelated leaf policies. After narrowing that dispatch, an internal branch in the async operation still left provider code and regex tables in the artifact. Selecting the effect handler before creating the future removed those dependencies. The standalone feature selects only Call and Sleep, the effects used by `rust/core/src/mcp/effects.rs` and its callees. MCP HTTP is a host callback here. Core WASM and native retain the general handler. The existing executor still owns abort propagation, error identity, settlement and completion ordering. The remaining 18.6% increase buys the integration evidence and cancellable task paths required when the declared peer supplies neither host.

### Packed results on int30d

| Consumer command | Clean | Patched | What completed on the patched build |
|---|---:|---:|---|
| `test-packed-native-sdk.mts` | 1 | 0 | Core, four protocols, A2A 15 admissions, MCP 2 and sandbox 2 |
| Core `test:pack <carrier> --sdk-archives <current> --deno` | 0 | 0 | Node, Bun 1.4.4, Deno, browser and workerd |
| Responses strict `test:pack` | 1 | 0 | No-runtime diagnostic, skew fallback, original/current pairings, replay trace, browser and worker |
| Chat Completions strict `test:pack` | 1 | 0 | Same runtime and peer matrix |
| Anthropic Messages strict `test:pack` | 1 | 0 | Same runtime and peer matrix |
| Gemini Interactions strict `test:pack` | 1 | 0 | Same runtime and peer matrix |
| `test-packed-companions.mts` | 1 | 0 | Node and Bun, native and WASM, original TS Core peer for A2A and MCP, no peer for sandbox, missing-runtime checks |
| MCP server `test:pack` | 1 on the earlier Arch16w2 control | 0 | Package's full runtime fixture including browser and worker |

Each strict protocol invocation passed `--native-tarball`, `--sdk-archives`, `--original-core-tarball` and `--original-protocol-tarball`. Each clean protocol failure was the same negative assertion after the positive native and WASM executions. I ran the commands individually past the first error. The full aggregate `pnpm test:pack` and the Next/worker matrix were outside this rerun.

### Verification scope and exceptions

The packed control and candidate used int30d. The patch is based on `2325a413`, and the changed paths have the same starting contents on both commits. I rebuilt the carrier and the affected standalone MCP WASM package. The other WASM modules came from the clean int30d build. The Core WASM build selects the full executor, as does native.

The initial scratch install omitted the sample manifests and pnpm pruned catalog entries. Restoring the manifests and frozen lockfile, reinstalling offline and using a shell launcher for pnpm fixed that setup. The first isolated MCP WASM build also exposed a timer gated on the decision feature. The fix enables the same abortable timer in the MCP feature. An earlier Cargo run was interrupted by the unit memory limit. On resume no orphaned cargo, rustc, Node or build jobs remained. Subsequent commands ran serially with incremental compilation disabled. The test profile used one Cargo job and no debug info.

| Check | Exit | Evidence |
|---|---:|---|
| Format, boundaries, generated types | 0 each | 1,095 generated modules checked |
| Workspace and wasm32 Clippy, warnings denied | 0 each | Earlier passes flagged slice indexing, function size and argument count. Corrected without lint exemptions. |
| Cargo tests for core, native and WASM together | 0 | 553 passed, one ignored offline chat stress profiling fixture. The native crate disables its own lib test harness. |
| Release builds | 0 each | MCP WASM, native, all 32 workspace packages and CLI |
| TypeScript | 0 | `pnpm exec tsc --noEmit` |
| Focused native and WASM | 0 each | 63 tests across nine files per backend |
| Focused ESLint | 0 | Split the phase reader after a complexity diagnostic |
| Full forced native on clean archive | 1 | 7,771 passed, 4 skipped, 11 failed in four offline benchmark files. Each failure traced to `git rev-parse HEAD` outside a Git checkout. |
| Forced native rerun of the four files | 0 | All 65 passed with Git metadata exposed through `GIT_DIR`, a scratch worktree and a temporary index. No SDK or test changes between runs. |
| Public API against original TS | 1 on both control and candidate | Identical two diagnostics on the team memory and board declarations |
| Public API against int30d | 0 | 32 packages, 52 JS entries, 103 target variants, 953 value names and 232 recursive declaration pairs |

The original TS comparison still needs a release decision. The differences are the team key variant in `agent/memory/persistence-types.d.ts` (introduced by `8aa08c76`) and managed board exports in `agent.d.ts` (`0f968b7f`). I compared the clean and patched outputs separately with the same script. The diagnostic lines matched byte for byte. The control uses the nine pre-patch archives and the unchanged package outputs for the remaining packages. No public declaration or API-check exception was added here.
