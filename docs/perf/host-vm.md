# Host effect batches

## Ownership rule

The portable Rust state machine evaluates every SDK decision with ordinary Rust control flow. The JS host executes only a straight-line list of reads, writes, presence checks, calls, construction, literal and aggregate creation, waits, exception capture, and register release. It returns the requested facts and original result or exception handles to Rust at the end of the batch. It cannot compare values, choose defaults, jump, interpret callback bodies, or choose cleanup. Deferred callbacks use a generic trampoline that sends their slot and arguments back to the same Rust machine. Cargo and the two JS carriers must drive the same Rust transitions through a host effect interface. A reviewer should be able to point to a Rust branch for every policy choice, including error and cancellation paths.

## Compaction proof

The two entry points select a summary attempt or a manual operation. Both enter
the same Rust `compact::attempt`. A manual operation additionally creates the
correlation, retains the provider report and commits a terminal record.
`session_host::Machine` polls a local Rust future. Operations accumulate in a
batch until Rust needs facts or must observe completion before leaving a scope.
Polling returns the batch, never an executable continuation. Only Rust holds the
program counter. Synchronous reads do not insert promise reactions.

Each invocation has its own arena. Slots 0 and 1 reference the host capabilities
and entry arguments. The next four slots hold undefined, null, true and false.
Slots 6 through 11 hold positional arguments with undefined for missing
values. The first scratch register is 12. Invoke combines a property read
with an immediate call and preserves an explicit receiver. Rust emits it
only where no intervening argument expression can run.
Rust allocates fresh handles for outputs and for one-shot completion tickets.
An effect can consume an earlier output in its batch. A thrown getter, callback
or rejected await stops the batch and places the original exception at the
ticket slot. Rust sees a thrown completion and selects recovery, cleanup or
propagation. A terminal throw refers to the original handle. No error text is
used as a substitute for the thrown object.

The binary carriers exchange Uint32Array packets. A return or throw has a
status and handle. A batch has status zero, a ticket, an operation count,
then counted operands and a final list of requested handles with text flags.
The host encodes the primitive type of each fact and sends string data only
when requested. The high bit on a text operand selects a shared dictionary key. Other
strings are length-prefixed UTF-16, including unpaired code
units. Numeric payloads use the two words of an IEEE 754 double. Host objects
and callable identities remain local. Existing session model and journal
ports retain their own packet formats.

The callback instruction binds a slot, without a body. A timer or cursor
callback passes its argument vector to Rust. The pending parent ticket remains
valid while that slot runs. Rust chooses the timeout reason, rejects unexpected
hook replacements and selects cursor receipts. Callback bodies in this proof
are synchronous and can return a host promise by identity.

## Cargo host

`run_engine::session_host::drive` uses `io::Host::call("session.effects", ...)`
and the same machine as both carriers. A host supplies a handle arena and its
capabilities. It receives a typed step represented as a Rust value and supplies
a completion or callback invocation. A callback return is delivered to the
host while the parent is still pending. The Cargo test uses a scripted host to
return an empty-history fact and checks the null result without loading JS.
This test covers admission. Complete model, observation and hook effects
require the application host to implement the corresponding capabilities.

## Overlapping calls and lifetime

The synchronous and asynchronous trampoline slots both pass their arguments to
the Rust callback registry. Synchronous calls must finish without an await.
The asynchronous carrier drains the same command format and returns each
settlement to the pending Rust future. A task that issues a new batch gets a
new single-use ticket. Callback completion order is independent of ticket order.

Long-lived ports retain an initial frame for their methods. Pins protect
additional handles passed to a later host operation, such as a worker factory
that can settle after cancellation. Rust requests truncation only once the
last pending ticket and the last pin are gone. A keep count of zero releases
the arena. Cargo hosts may return an Invoke event on a retained frame and
a Release event when the host no longer needs that port. Release cannot
interrupt a pending ticket.

When Rust asks for identity facts, the carrier interns nonnumeric values
within the reply. Two references to the same object get the same integer.
Numbers retain their IEEE bits so Rust decides equality for NaN and signed
zero. No identity map survives the exchange.

## Reusable exchange storage

An active invocation leases a scratch frame. A nested callback obtains another
frame, so the caller can resume partway through a batch after the callback
returns. Up to 16 small frames are recycled, retaining only numeric packet
storage. Registers remain private to one arena. A frame cannot return to the
pool during an await.

The carrier reads the receipt length followed by the receipt words. It writes
the response over the same view and returns the number of words written. A
negative count requests a larger view. Slot 0xffffffff drains the pending
packet exactly once without polling the Rust continuation again. Rust checks
the input length before decoding and bounds the response size to i32::MAX.
N-API borrows the typed slice for the call. The WASM binding uses wasm-bindgen
mutable slice copy-in and copy-out, so a memory grow never leaves the host
with a stale view. This is still a copy on WASM.

For literal and property strings the high bit of a length word selects a
dictionary index. Rust supplies this immutable dictionary once per carrier
class. Unlisted strings retain the length and UTF-16 encoding. The dictionary
does not select operations or determine the order of reads.


## Storage lifetime

A zero watermark from Rust means no tickets, pinned callbacks or listeners
remain. The carrier can reuse that empty machine for the same binding. Ticket
numbers continue increasing across uses. A released arena drops all JS values
and rejects any later callback before accessing the machine. Suspended and
reentrant calls lease independent frames. Neither the dictionary nor the
idle pool contains any caller data. The pool holds at most eight machines per
binding. Other releases free the WASM resource immediately.

The idle pool pairs each machine with its cleared register file. A new file
starts with 128 slots. The carrier discards a file over 2,048 slots or one
released without Rust's idle watermark. A new arena wraps each lease so an
old callback cannot address a reused register file. Rust writes the command
words directly from borrowed operands. The typed Cargo host receives the
same operations as owned effects. The pinned task survives each exchange,
and a suspended callback retains its channel until its ticket settles.
