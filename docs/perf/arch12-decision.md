# Compaction decision

**Keep the arch9-style direct TypeScript effect executors for release.** Arch12 failed the 3% limit in every pair and missed the 1.5 µs in-workload exchange budget. I stopped at compaction and made no integration snapshot.

The table uses the lower quartile as a practical low-load floor and shows the median alongside it. These are observed floors in ms per fresh public operation from three runs of 24 paired blocks, not physical limits. Both designs use the Rust run engine. Manual includes three setup turns.

| Backend | Operation | Arch9 direct Q1 / median | Arch12 VM Q1 / median | Paired change |
|---|---|---:|---:|---:|
| Native | Empty | 0.751 / 0.830 | 0.933 / 1.017 | +22.44% |
| Native | Manual | 4.708 / 4.912 | 5.597 / 5.916 | +17.74% |
| WASM | Empty | 1.058 / 1.188 | 1.241 / 1.347 | +13.91% |
| WASM | Manual | 5.749 / 6.063 | 6.434 / 6.872 | +12.27% |

Reusing machines and registers eliminated new machine allocations after warmup. Isolated exchanges cost 0.60–0.84 µs. Interleaving host work raised that to 2.91–3.49 µs. Native profiling found similar instruction counts and 3.3× as many cycles per exchange after host work. Even when prerecorded replies bypassed Rust entirely, native setup retained a median 320 µs gap versus direct execution. WASM's equivalent estimate was inconclusive.

For deeper Rust ownership, move whole operations into Rust and cross only for real host effects. The measured cost argues against a register-level exchange for each group of SDK field reads. See the [profile and controls](arch12-profile.md) and [paired results](progress.md#arch12-compaction).
