# Public TypeScript declarations from Rust

The SDK generates public TypeScript declarations for the pilot, 143 Core
modules, and 92 companion package modules. The TypeScript output is checked in
so editors and TypeScript-only builds can resolve the existing source paths.
Cargo applications can import the portable contracts through
`ai_agent_sdk_core::public_types::contracts` and
`ai_agent_sdk_core::public_types::companions`, following the source module
hierarchy. The Core native binding ABI is 92.

`pnpm rust:artifacts` regenerates declarations using a dependency-free host Rust
executable. CI checks declaration and runtime facade drift before building artifacts.
The Rust-share metric excludes generated modules and marked declaration sections. In mixed
modules, sections preserve the order of declarations, runtime statements,
and mixed import or export bindings.
[Runtime facade generation](rust-facadegen.md)

## Add or change a Rust type

Use `record!` for data records and host contracts. The Rust library expands
`data` records into public Serde structs. The host executable expands the same
field types, names, and Rust doc attributes into TypeScript. A nested record
uses a named Rust struct with the `inline` projection when the TypeScript
signature requires an anonymous object.

```rust
record! {
    #[doc = "Example option shared by both SDKs."]
    exported named data Example {
        readonly id: String => "id";
        readonly tags: ReadonlyArray<String> => "tags", "Option::is_none";
    }
}
```

The Rust type of `tags` is `Option<Vec<String>>`. An absent value omits the
JSON key, and a present value is deserialized as its underlying type. For an
optional `JsonValue`, this preserves explicit JSON `null` as a value distinct
from an omitted key. Field access markers control projection to readonly
properties, mutable properties, quoted keys, or method signatures.

Use `literals!` for string enums and `union!` for sum types. Struct variants
can carry fixed-tag enum fields or fixed scalar markers such as `Int<1>` and
`Bool<false>`. This makes Serde validate the literal discriminants while
projecting them inline. For merge-extensible event unions with a documented
external branch, place that branch in `fallback` so Serde attempts the known
variants first. Interface inheritance projects through `extends`; data types
can flatten their underlying base records into the JSON object.

## JavaScript host types

Use `host` records for values with JavaScript objects or methods. The Rust
fields use typed markers such as `AbortSignal`, `Promise<T>`,
`AsyncIterable<T>`, and `JsFn<(Arg<Name, T>, OptArg<OtherName, U>), Result>`.
Callback argument labels come from the symbol registry. These types describe
the shape of a host object and do not run JavaScript in Cargo applications.

Use native generic parameters and a marker trait for constrained host types.
The hook parameter defaults to `HookEventName` and projects with its published
TypeScript bound and default. `Index<Source, Key>`, `KeyOf<T>`,
`And<A, B>`, and `Omit<T, Keys>` preserve type operators without storing
expressions as strings. Structural markers also cover type queries, tuples,
constructors, generic methods, index signatures, template literals, and the
conditional and mapped expressions used by the decision adapter. `Undefined`
in a union is separate from an optional property in TypeScript. JSON records
represent a property allowing `undefined` with an omitted key in Rust.

Resolve references to another migrated declaration through its Rust type.
The external symbol registry documents named dependencies whose declarations
live outside the generated contracts. Opaque JavaScript objects use `JsRef<Tag>`.
JSON-shaped external payloads use `DataRef<Tag>`, a tagged transparent wrapper
over `serde_json::Value` that retains the external contract name in TypeScript.
The Rust types validate their own fields and discriminants and preserve these
external JSON payloads for the owning module. Branded IDs use `Brand<String, Tag>`.
Inline imports record the external symbol and module path as structural metadata.
[External symbol registry](../rust/core/src/public_types/support/symbols.rs)

Use `alias! ... as ...` when the portable type has a different representation
from its TypeScript projection. For example, the conformance suites use a
filtered Rust enum to validate membership and project that subset with
TypeScript's `Extract` or `Exclude`. Rust exposes the decision-answer relation
through an associated type and represents dynamic answer maps with typed values.

## Syntax exceptions

The generator accepts free text only for four named declarations.

| Declaration | TypeScript construct |
| --- | --- |
| `HookEventName` | Indexed `typeof` query on the exported hook event tuple |
| `HooksConfig` | Mapped optional configuration keyed by each event’s own handler type |
| `ScopedWorkerSessionOptions` | Mapped projection preserving one field type per key |
| `PublicContentEvent` | Distributive conditional over an external event union |

Generation reports the number of exceptions and the count of emitted members.
The denominator includes alias declarations and properties and methods in
interfaces, inline records, and generated class fields. The current count is
**4 of 6,251**. The emitter fails if the count reaches 5%.

## Verify

```sh
node scripts/generate-public-types.mjs
node scripts/generate-public-types.mjs --check
pnpm rust:artifacts && pnpm workspace:build && pnpm build:cli
node scripts/check-public-api.mjs /tmp/sdk-baseline-65bdc1d
```

Register Core modules in
`rust/core/src/public_types/contracts/outputs.rs`. Use `publish_schema!` to
list declarations and type links in source order. In mixed modules, place
markers around each generated section and use `section()` between sections
in the emitter. Sections can also contain type bindings in a mixed import
or export, or `declare` fields in a class.

Register companion modules in `scripts/rust-typegen/companions.rs`. Use
`publish!` for declarations and `publish_exports!` for type-only forwarding.
List the emitter for each marked section in source order.

Use Rust doc attributes on records, variants represented by nested records,
fields, and aliases to keep the exported JSDoc with the schema. Use a native
base record containing only the inherited wire fields when a TypeScript
interface narrows a property. An `as` projection can preserve utility type
syntax while naming a concrete Cargo representation. For example, a required
TypeScript property that permits `undefined` can use an optional Rust field
that omits the JSON key while keeping explicit JSON `null` in a JSON payload.
