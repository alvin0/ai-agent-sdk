//! Core contract schema for `internal/rust-host/http-adapter.ts`.

use crate::public_types::contracts::internal::rust_host::executor_types::RunRustTaskOptions;
use crate::public_types::contracts::internal::rust_host::host::RustHostOptions;
use crate::public_types::contracts::internal::rust_runtime::task::PreparedProviderBody;
use crate::public_types::*;
schema_ref!(host ModelAdapter => "ModelAdapter");

record! {
    internal inline host AdapterStreamHostPart2Shape {
        mutable prepared_body: PreparedProviderBody => "preparedBody", "Option::is_none";
    }
}

record! {
    internal named host AdapterStream {
        mutable plan: Unknown => "plan";
        mutable host: And<RustHostOptions, AdapterStreamHostPart2Shape> => "host";
        mutable task_options: RunRustTaskOptions => "taskOptions";
    }
}

literals! {
    internal inline AdapterMethodsListKeyValue {
        ListModels => "listModels",
    }
}

literals! {
    internal inline AdapterMethodsResolveKeyValue {
        ResolveModel => "resolveModel",
    }
}

literals! {
    internal inline AdapterMethodsPrepareKeyValue {
        PrepareCall => "prepareCall",
    }
}

literals! {
    internal inline AdapterMethodsStreamKeyValue {
        Stream => "stream",
    }
}

record! {
    internal named host AdapterMethods {
        mutable list: Index<ModelAdapter, AdapterMethodsListKeyValue> => "list";
        mutable resolve: Index<ModelAdapter, AdapterMethodsResolveKeyValue> => "resolve";
        mutable prepare: Index<ModelAdapter, AdapterMethodsPrepareKeyValue> => "prepare";
        mutable stream: Index<ModelAdapter, AdapterMethodsStreamKeyValue> => "stream";
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelAdapter]] from "../../contract/adapter.ts");
        section();
        link(type_only [[PreparedProviderBody], [RustTaskBindings]] from "../rust-runtime/task.ts");
        link(type_only [[RunRustTaskOptions]] from "./executor.ts");
        link(type_only [[RustHostOptions]] from "./host.ts");
        item(AdapterStream);
        item(AdapterMethods);
    }
}
