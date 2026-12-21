//! Core contract schema for `agent/team/team-support.ts`.

surface_use!(crate::public_types::*);

record! {
    internal named data TeamTimeouts {
        mutable dispose_timeout_ms: f64 => "disposeTimeoutMs";
        mutable operation_timeout_ms: f64 as Either<f64, Undefined> => "operationTimeoutMs",
            "Option::is_none", required;
        mutable observer_timeout_ms: f64 => "observerTimeoutMs";
        mutable wait_timeout_ms: f64 as Either<f64, Undefined> => "waitTimeoutMs", "Option::is_none", required;
        mutable min_wait_timeout_ms: f64 => "minWaitTimeoutMs";
    }
}

record! {
    internal inline data WaitSchemaPropertiesTargetsItemsShape {
        mutable r#type: String => "type";
    }
}

record! {
    internal inline data WaitSchemaPropertiesTargetsShape {
        mutable r#type: String => "type";
        mutable items: WaitSchemaPropertiesTargetsItemsShape => "items";
        mutable min_items: f64 => "minItems";
        mutable description: String => "description";
    }
}

record! {
    internal inline data WaitSchemaPropertiesTimeoutMsShape {
        mutable r#type: String => "type";
        mutable description: String => "description";
    }
}

record! {
    internal inline data WaitSchemaPropertiesShape {
        mutable targets: WaitSchemaPropertiesTargetsShape => "targets";
        mutable timeout_ms: WaitSchemaPropertiesTimeoutMsShape => "timeoutMs";
    }
}

record! {
    internal inline data WaitSchemaShape {
        mutable r#type: String => "type";
        mutable properties: WaitSchemaPropertiesShape => "properties";
        mutable required: Vec<String> => "required";
        mutable additional_properties: bool => "additionalProperties";
    }
}

alias! {
    internal WaitSchema = WaitSchemaShape;
}

publish_schema! {
    emit {
        link(type_only [[JsonValue]] from "../../primitives/index.ts");
        section();
        link(type_only [[TeamMemberAttachmentOptions], [TeamToolAccess]] from "./contracts.ts");
        link(type_only [[AgentTeamOptions], [AgentTeamMember]] from "./types.ts");
        link(type_only [[AddressableMember], [LocalMemberRuntime]] from "./team-runtime-types.ts");
        item(TeamTimeouts);
        item(WaitSchema);
    }
}
