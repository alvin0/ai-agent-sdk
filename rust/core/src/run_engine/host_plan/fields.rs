// Numeric values shared by both ends of the private session binding.
// The type generator includes this vocabulary with its own emitters.
macro_rules! session_fields {
    ($codes:ident, $facts:ident, $flags:ident, $host:ident) => {
        $flags!(CallGrant { DEFAULT_TOKENS: 1, INVOCATION_TOKENS: 2, SAME_MODEL: 4 });
        $host!(AdapterFacts {
            enabled: 1, middleware: 2, registered: 4, plugin: 8, inspected: 16, eligible: 32,
        });
        $flags!(AdapterGrant { LOOKUP: 1, INSPECT: 2, USE_ADAPTER: 3, SKIP: 4 });
        $codes!(CursorGrant {
            IGNORE: 0.0, READ: 1.0, WAIT: 2.0, CONSUME: 3.0, CONSUME_FAILURE: 4.0, CLOSED: 5.0,
            BUFFER: 6.0, LATE: 7.0, LATE_FAILURE: 8.0, ACCEPT: 9.0, FAIL: 10.0, CLOSE: 11.0,
            CLOSE_BUFFERED: 12.0, CLOSE_FAILED: 13.0, FLUSH: 14.0, WAKE: 15.0, END: 16.0,
            DELEGATE: 17.0, REFUSE: 18.0, STAMP: 19.0, DELIVER: 20.0, TIMED: 21.0
        });
        $codes!(CursorReceipt {
            PULL: 1.0, VALUE: 2.0, ERROR: 3.0, CLOSE: 4.0, PROGRESS: 5.0, TIMEOUT: 6.0,
            END: 7.0, FULL: 8.0, REFUSED: 9.0, CHUNK: 10.0, TIMED: 11.0, FILLED: 12.0
        });
        $codes!(ModelRouteCode {
            LOOKUP_ADAPTER: 1.0, READ_CONTEXT: 2.0, LOOKUP_TRANSPORT: 3.0, REGISTRY: 4.0, ADAPTER: 5.0, TRANSPORT: 6.0
        });
        $codes!(DrainCode { PROBE: -1.0, ABANDONED: -2.0, RECEIPTS: 0.0 });
        $facts!(ModelSourceFacts {
            named: 1, direct: 2, checked_adapter: 4, adapter: 8, checked_context: 16, observed: 32,
            checked_transport: 64, transport: 128
        });
        $facts!(ReadFacts { active: 1, current: 2, registry: 4, failed: 8 });
        $facts!(DrainFacts { settled: 1, nested: 2, abandoned: 4 });
        $facts!(TerminalFacts { failed: 1, release: 2, close: 4, hook_aborted: 8 });
        $host!(TurnFacts {
            inline: 1, exact: 2, pinned: 4, programs: 8, source: 16, ask: 32, scoped: 64, disabled: 128
        });
        $host!(WaveFacts {
            listener: 1, heard: 2, hold: 4, execute: 8, commit: 16, first: 32,
            aborted: 64, cleaning: 128, late: 256, after_batch: 512, timed: 1024
        });
        $host!(SlotFacts {
            pending: 1, scoped: 2, aborted: 4, cleanup: 8, cut: 16, first: 32, ending: 64, promise: 128, fatal: 256
        });
        $flags!(WaveGrant { LISTEN: 1, HOLD: 2, COMMIT: 4, CLEANUP: 8, LINGER: 16, LATE: 32, TIMED: 64 });
        $flags!(SlotGrant { WAIT: 1, PROBE: 2, DEFER: 4, DEADLINE: 8, ENDING: 16, CANCEL: 32, DRAIN: 64, CLOSE: 128 });
        $flags!(PreparationGrant { RENDER: 1, WORK_TIME: 2, REQUIRES_REPORT: 4, EXACT_STREAM_LIMIT: 8, PRESSURE: 16 });
    };
}
