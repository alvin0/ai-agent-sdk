# Managed team collaboration

The Codex Rust workspace is a design reference. This plan uses the SDK's own session model, tool contracts and persistence format. A and B are implemented. C through E remain proposals.

| Milestone | Codex pattern | SDK owner and proposed surface |
|---|---|---|
| A | Memories extension, read injection, staged consolidation, child history selection | Rust team memory, managed tool catalog and session request context. See below. |
| B | Message board backend, host routing, permissions and subscriptions | Rust `team/forum` with a BoardBackend and CAS adapter alongside `team/board`. Channels and reply threads, post vs silent append, caller-scoped request ids, explicit opt-out and quiet previews. Keep task tools. Enforce read/post/reply rights, bounded mentions, 64 KiB posts, 20k character reads and ~12 KB results. |
| C | Registry, graph store, roles, mailbox and delivery modes | Rust AgentPath and open/closed parent edges with host save/restore. Bounded `list_agents`, role registration/listing, nickname allocation, relative subtree addressing. Children intersect authority. Map queue, wake and new task to quiet, wakeup and followup. Cap completion previews near 1,000 tokens with recovery hints. |
| D | Shared rollout allowance, pending spawn guard, execution permits and residency | Rust team budget with token/cost limits and threshold reminders. Charge in-flight usage after the start gate closes. Guard slot, edge and session until publication. Bound depth, total, running and resident workers independently. |
| E | Separate lead and child instructions | Configurable delegation guidance, keep critical work local, disjoint writes, productive waits. Expand the offline sample and usage docs. |

## A. Contract

* Opt in with `ManagedAgentTeamOptions.memory` (limits, optional seed and binding). Each managed team owns one shared state distinct from every session's AgentMemory. A role can set `memory: 'off'` to suppress both tools and injection. Names come from the coordinator, never tool arguments. Attribute writes to /root or /root/worker.
* `memory_note({kind,text,id?})` appends when id is absent and upserts a pinned record when present. Use the six AgentMemory kinds. `memory_read({query?,kinds?,limit?})` searches shared records and returns bounded results with author and id. Render objective, constraint, decision, fact, progress and next-step context within maxInjectedChars, including headings. Pin before notes and prefer recent notes. Refresh per request without appending the summary to history. Treat member content as data.
* Support `fork: 'all' | 'none' | 'memory'` alongside existing fresh/fork context on spawn. Memory uses a fresh brief and shared summary without copying lead history. Reject ambiguous requests and unavailable memory. Role restrictions remain authoritative. Existing defaults, schemas and session memory behavior stay intact when disabled.
* Target defaults of 1,024 records, 65,536 characters per item, 1 MiB of retained characters and 12,000 injected characters. Enforce finite read and search bounds. Reject writes beyond capacity rather than silently erasing evidence. Allow host-directed offline consolidation via explicit snapshot input and replacement seeds. Never run a background summarizer.

## Ownership and effects

Rust `team/memory` owns validation, ordering, search, author identity and snapshot conversion. Managed session admission shares the handle with permitted members. The run engine issues typed store load/commit requests through the existing memory-store host effect. JS invokes the store with signal and logger and returns a receipt. Rust owns revision checks and publication. No locks across awaits. The board reuses this effect port. Future graph effects should follow the same separation.

Use `defineMemoryStore` with `MemoryScope {kind:'team', namespace}` and a stable team id, isolated from conversation and fixed keys. Load before first use. Reuse version 1 AgentMemorySnapshot items with a reversible team envelope preserving authors and record class. Commit using the exact loaded revision or null on first write. Do not overwrite a conflict. Required failure blocks publication, best-effort continues locally with persistence disabled. Never use a failed load as permission to create a remote record.

## Rollout

No migration for existing teams. Opted-in hosts reserve the two names, choose a stable id for resume and scope storage by tenant. Test Rust limits, role denial, CAS failures and concurrent writers, model-visible behavior on native and WASM, and a worker without Node builtins. Compare three adjacent paired runs of team-3, team-12 and team-3-factory against the unchanged release with memory absent. Exercise enabled memory separately.


## B. Delivered contract

Opt in with [messageBoard](../multi-agent.md#a-message-board-for-managed-teams). The coordinator derives author paths, selects the catalog and queues quiet previews through the existing mailbox. The task list keeps its separate state and tools. Channel permissions are host policy and reapply on reopen. The journal persists posts, silent appends and subscription changes including caller request ids. The host executes load and compare-and-swap using a team-scoped MemoryBinding with a board-specific key. A successful reload reconstructs threads, subscriptions and retry receipts without replaying notices. Durable boards have one active writer per team, with conflict detection and explicit reopen rather than automatic merging.
