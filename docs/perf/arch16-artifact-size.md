# Arch16 • Where the binding bytes go

The installed Linux x64 GNU addon is **61,789,912 bytes**. The core WebAssembly module is **28,852,506 bytes**. Roughly 19% of each file is names and symbol metadata. Most executable space goes to glue and specialized Rust code. These numbers describe uncompressed files, not cold-start time, download size, RSS or live memory.

This is a static inventory at source revision `a657bf8b`. The files matched the accepted b35 artifacts byte for byte. No integration rebuild or modification of either binary was performed. The addon includes the companion features by default (`rust/native/Cargo.toml:14–30`). Core WASM selects the SDK runtime, MCP and all four wire codecs (`rust/wasm/Cargo.toml:16–26`). Separately distributed protocol, sandbox, A2A and MCP modules and the JS loaders are **excluded** from WASM file totals.

| Artifact | SHA-256 |
|---|---|
| `rust/npm/linux-x64-gnu/sdk.node` | `cc92b7a8e90ccec43158ec3a85075b298deeb7236b91f9824031aae85f3e27ec` |
| `target/sdk-wasm/sdk_bg.wasm` | `78a2c1b82ef9636428bf13eaa838cbbc88650901c387cbe69620d486eb55f89e` |

## File layout

| ELF section group | Bytes | WASM section group | Bytes |
|---|---:|---|---:|
| .text | 42,482,678 | Code including body lengths and section framing | 22,500,615 |
| .symtab + .strtab | 11,730,656 | Custom name | 5,526,140 |
| .gcc_except_table + .eh_frame + .eh_frame_hdr | 5,591,120 | Data | 763,000 |
| .rodata | 1,134,976 | Export | 21,182 |
| .rela.dyn | 467,784 | Function | 20,385 |
| .data.rel.ro | 339,944 | Element | 14,350 |
| Other sections, headers and alignment | 42,754 | Other sections and header | 6,834 |

ELF .strtab alone is 9,909,296 bytes and .symtab is 1,821,360. No DWARF debug sections were present. The WASM custom name section survives wasm-bindgen. Its other custom sections are producers and target_features. Panic messages, constants, tables, format strings and static Rust source paths can share data segments. Even assigning **all** .rodata or all WASM data to such tables would not explain the file sizes. Unwind sections additionally cover error clean-up and stack walking. Removing them is a different safety decision from stripping names.

## Attributed code bytes

For ELF I used `size -A`, `readelf -SW` and `nm -S -C --size-sort`. I grouped T/t symbols once per address, taking the first size-sorted alias. This accounts for 42,210,572 bytes in 37,171 addresses. The balance includes alignment and unattributed code. Neither twiggy nor llvm-size was installed. A read-only section walk decoded unsigned LEB128 lengths, counted 88 function imports, and associated each defined body with its function index in the name subsection. It accounted for 22,500,607 bytes in 19,990 bodies.

I assigned each demangled symbol to its first Rust path after removing crate hashes. Trait impls land under the first type path, and a generic function's instantiating crate can differ from its apparent owner. These estimates cannot allocate inlined instructions back to the original library. The rows below are selected groups, with nested subtotals separated.

| First path | ELF | WASM |
|---|---:|---:|
| ai_agent_sdk_core | 25,081,978 | 14,941,860 |
| napi | 5,329,554 | — |
| core | 3,329,422 | 2,657,316 |
| ai_agent_sdk_native or ai_agent_sdk_wasm | 2,212,352 | 1,898,366 |
| alloc | 2,016,766 | 661,319 |
| serde_json | 1,976,815 | 474,879 |
| serde | 921,591 | 200,515 |
| regex_automata | 302,786 | 301,320 |
| hashbrown | 230,174 | 150,224 |
| regex_syntax | 166,649 | 171,426 |

| Within ai_agent_sdk_core | ELF | WASM |
|---|---:|---:|
| js_glue | 16,338,664 | 7,106,196 |
| run_engine | 2,264,004 | 2,500,414 |
| team | 757,160 | 649,873 |
| composition | 491,700 | 426,500 |
| observability | 451,147 | 355,219 |
| wire | 433,892 | 145,758 |
| node | 403,139 | 367,042 |
| agent_loop | 398,664 | 333,931 |
| provider_http | 375,549 | 420,124 |
| agent_definition | 332,871 | 352,340 |

Within js_glue, promise alone accounts for 3,050,689 / 1,393,954 bytes (native / WASM), agent for 2,871,586 / 1,267,014, provider for 1,451,096 / 710,079 and composition for 1,289,654 / 604,353. This makes ownership of asynchronous work a size issue as well as a latency issue.

Overlapping name searches give evidence of specialization. Symbols containing `::<` account for 25,582,619 / 11,920,084 bytes, those mentioning serde for 4,295,460 / 2,556,356, those mentioning `::deserialize` for 2,785,354 / 1,731,031 and drop glue for 2,128,011 / 1,138,807. Do not add those estimates together. Repeated type-specific serializers and future state machines are plausible targets. This does not establish multiple linked serde versions. Direct panic-named functions account for only 13,807 / 3,458 code bytes, which excludes their string data and inlined checks.

The largest WASM function was the run-engine Completion deserializer at 113,941 bytes, followed by agent_definition policy at 102,074. The largest native text symbol was the team worker's BridgeHost run future at 58,079 bytes. One anonymous 50,656-byte read-only ELF symbol is insufficient evidence to identify a particular table.

## Build and decisions to evaluate

`Cargo.toml:31–43` sets release thin LTO and strips debuginfo. With no local overrides, the Cargo release defaults supply opt-level 3 and 16 codegen units. wasm-release inherits release and overrides LTO to fat and units to one. The profiling profile retains line tables and disables stripping. The native script copies a release library. Only leaf WASM builds request name-section removal in `scripts/build-rust-artifacts.mts:63–75`. The JS exception-wrapper specialization changes neither module's code bytes.

1. Archive private symbolized twins keyed by build ID or digest. Compare symbol stripping of a copy of the addon and removal of the core name section. The section totals give approximate space ceilings before alignment. Retain dynamic exports, check stack diagnostics and crash symbolization, then verify Node, browser and Edge loading.
2. Measure how much generated code comes from repeated closure, promise and serde specializations. Prioritize one typed HTTP lifetime and one reusable completion decoder. Keep specialized wire encoders where they win. Measure actual emitted bytes before assuming a generic signature can be shared.
3. Audit optional feature reachability, especially testkit, Node-only effects in WASM and codecs also shipped separately. Verify the package/export contract and offline behavior before splitting. Avoid moving an existing cost to another mandatory artifact.
4. Evaluate size optimization and codegen settings separately on a production copy. Preserve unwind and exception behavior. Record compressed bytes, compile and first-use time, allocations, resident and linear memory, sustained throughput and tail latency under the agreed quiet window. Apply the paired +3% ceiling, investigating reliable smaller regressions too. None of these changes was applied.
