//! Core contract schema for `composition/embedding/call-host.ts`.

use crate::public_types::contracts::embedding::usage::EmbeddingUsageReport;
use crate::public_types::*;

union! {
    internal inline data PlanEstimatedTokensUnion {
        Number(f64),
        String(String),
    }
}

record! {
    internal named data Plan {
        mutable batch_index: f64 => "batchIndex";
        mutable start: f64 => "start";
        mutable end: f64 => "end";
        mutable estimated_tokens: PlanEstimatedTokensUnion => "estimatedTokens";
        mutable bytes: f64 => "bytes";
    }
}

record! {
    internal inline data TaskResultVectorsItemObject1Shape {
        mutable batch: f64 => "batch";
        mutable position: f64 => "position";
    }
}

union! {
    internal inline data TaskResultVectorsItemUnion {
        Object1(Box<TaskResultVectorsItemObject1Shape>),
        Null(Null),
    }
}

record! {
    internal inline data TaskResultUsageWarningsItemShape {
        mutable batch: f64 => "batch";
        mutable code: f64 => "code";
    }
}

record! {
    internal named data TaskResult {
        mutable batches: Vec<f64> => "batches";
        mutable vectors: Vec<Group<TaskResultVectorsItemUnion>> => "vectors";
        mutable usage: EmbeddingUsageReport => "usage";
        mutable usage_warnings: Vec<TaskResultUsageWarningsItemShape> => "usageWarnings";
    }
}

publish_schema! {
    emit {
        link(type_only [[EmbeddingModelHandle]] from "../../embedding/handle.ts");
        section();
        link(type_only [[EmbeddingUsageReport]] from "../../embedding/usage.ts");
        section();
        link(type_only [[EmbeddingHandleDependencies]] from "./handle-types.ts");
        section();
        item(Plan);
        item(TaskResult);
    }
}
