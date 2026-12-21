//! Core contract schema for `internal/rust-host/integration.ts`.

use crate::public_types::*;

literals! {
    internal named Profile {
        McpClient => "mcp-client",
        A2a => "a2a",
        McpServer => "mcp-server",
    }
}

record! {
    internal named host Terminal {
        method success: JsFn<(), Void> => "success";
        method fail: JsFn<(OptArg<symbols::Code, String>,), Void> => "fail";
        method abort: JsFn<(), Void> => "abort";
    }
}

record! {
    internal named host Integration extends [Terminal] flatten [base: Terminal] {
        method attempt: JsFn<(Arg<symbols::Number, f64>,), Terminal> => "attempt";
    }
}

publish_schema! {
    emit {
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        section();
        item(Profile);
        item(Terminal);
        item(Integration);
    }
}
