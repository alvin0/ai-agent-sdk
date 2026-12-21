use super::super::super::*;

external! { data ResourceBreach => TypeResourceBreach }
external! { data ResourceLimits => TypeResourceLimits }
external! { data ResourceUsage => TypeResourceUsage }

record! {
    #[doc = "How an execution is supervised."]
    exported named data SuperviseOptions
        extends [ResourceLimits]
        flatten [base: ResourceLimits] {
        #[doc = "Sampling period. Shorter bounds the overshoot and costs more."]
        readonly interval_ms: f64 => "intervalMs", "Option::is_none";
        #[doc = "Platform identifier; defaults to the running one. Injectable for tests."]
        readonly platform: String => "platform", "Option::is_none";
    }
}

record! {
    #[doc = "What supervision observed, and whether it intervened."]
    exported named data SupervisionResult
        extends [ResourceUsage]
        flatten [base: ResourceUsage] {
        #[doc = "Whether the execution was ended by supervision rather than by itself."]
        readonly terminated: bool => "terminated";
        #[doc = "Which limit it exceeded, when it was ended for exceeding one."]
        readonly breach: ResourceBreach => "breach", "Option::is_none";
    }
}

record! {
    #[doc = "A supervision in progress."]
    exported named host Supervision {
        #[doc = "Resolves when execution ends or watching is stopped, with the usage observed so far."]
        readonly done: Promise<SupervisionResult> => "done";
        #[doc = "Stop watching without ending the execution."]
        method stop: JsFn<(), Void> => "stop";
    }
}

publish! {
    emit_0
    imports []
    items [
        SuperviseOptions,
        SupervisionResult,
        Supervision,
    ]
}

record! {
    #[doc = "One sample of the process tree rooted at `root`."]
    internal named data TreeSample {
        readonly memory_bytes: f64 => "memoryBytes";
        readonly processes: f64 => "processes";
        readonly cpu_ms: f64 => "cpuMs";
    }
}

publish! {
    emit_1
    imports []
    items [
        TreeSample,
    ]
}

pub mod symbols {
    symbols! {
        TypeResourceBreach => "ResourceBreach",
        TypeResourceLimits => "ResourceLimits",
        TypeResourceUsage => "ResourceUsage",
    }
}
