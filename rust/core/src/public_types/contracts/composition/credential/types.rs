//! Core contract schema for `composition/credential/types.ts`.

use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::*;

record! {
    exported named host CredentialOperationOptions {
        readonly signal: AbortSignal => "signal";
        readonly logger: SdkLogger => "logger";
    }
}

literals! {
    internal inline CredentialSourceKindValue {
        CredentialSource => "credential-source",
    }
}

query!(TypeOfCREDENTIALCAPABILITYAPIVERSION = Int<1> => "CREDENTIAL_CAPABILITY_API_VERSION");

union! {
    internal inline host CredentialSourceResolveResultUnion {
        String(String),
        Promise(Promise<String>),
    }
}

record! {
    exported named host CredentialSource {
        readonly kind: CredentialSourceKindValue => "kind";
        readonly api_version: TypeOfCREDENTIALCAPABILITYAPIVERSION => "apiVersion";
        readonly id: String => "id";
        readonly resolve: JsFn<(Arg<symbols::Options, CredentialOperationOptions>,),
            CredentialSourceResolveResultUnion> => "resolve";
    }
}

union! {
    exported named host CredentialInput {
        String(String),
        CredentialSource(Box<CredentialSource>),
    }
}

generic_record! {
    exported named data CredentialRecord<Value (Value2) [] []> {
        readonly value: Value => "value";
        readonly revision: String => "revision";
    }
}

generic_record! {
    exported named data CredentialCommitInput<Value (Value2) [] []> {
        readonly value: Value => "value";
        readonly expected_revision: Either<String, Null> => "expectedRevision";
    }
}

record! {
    exported named data CredentialCommitResult {
        readonly revision: String => "revision";
    }
}

literals! {
    internal inline CredentialStoreKindValue {
        CredentialStore => "credential-store",
    }
}

generic_record! {
    exported named host CredentialStore<Value (Value2) [] []> {
        readonly kind: CredentialStoreKindValue => "kind";
        readonly api_version: TypeOfCREDENTIALCAPABILITYAPIVERSION => "apiVersion";
        readonly id: String => "id";
        readonly label: String => "label";
        readonly read: JsFn<(Arg<symbols::Options, CredentialOperationOptions>,),
            Promise<Either<CredentialRecord<Value>, Undefined>>> => "read";
        readonly commit: JsFn<(Arg<symbols::Input, CredentialCommitInput<Value>>, Arg<symbols::Options,
            CredentialOperationOptions>,), Promise<CredentialCommitResult>> => "commit";
    }
}

literals! {
    internal inline CredentialStoreDefinitionArgument2Value {
        Kind => "kind",
        ApiVersion => "apiVersion",
    }
}

generic_alias! {
    exported CredentialStoreDefinition<Value (Value2) [] []> = Omit<CredentialStore<Value>,
        CredentialStoreDefinitionArgument2Value>;
}

alias! {
    exported CredentialSourceDefinition = Omit<CredentialSource, CredentialStoreDefinitionArgument2Value>;
}

publish_schema! {
    emit {
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[CREDENTIAL_CAPABILITY_API_VERSION]] from "./config.ts");
        item(CredentialOperationOptions);
        item(CredentialSource);
        item(CredentialInput);
        item(CredentialRecord<Parameter<symbols::Value2>>);
        item(CredentialCommitInput<Parameter<symbols::Value2>>);
        item(CredentialCommitResult);
        item(CredentialStore<Parameter<symbols::Value2>>);
        item(CredentialStoreDefinition<Parameter<symbols::Value2>>);
        item(CredentialSourceDefinition);
    }
}
