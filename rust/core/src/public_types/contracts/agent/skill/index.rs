publish_schema! {
    definition_types {
        binding([type SkillCandidate] ",");
        binding([type SkillCandidateRejectionReason] ",");
        binding([type SkillCatalogDiagnostic] ",");
        binding([type SkillDefinition] ",");
        binding([type SkillDefinitionInput] ",");
        binding([type SkillInvocationPolicy] ",");
        binding([type SkillLookupOptions] ",");
        binding([type SkillProvider] ",");
        binding([type SkillProviderListOptions] ",");
        binding([type SkillResourceBase] ",");
        binding([type SkillResourceSummary] ",");
        binding([type SkillSource] ",");
        binding([type SkillSummary] ",");
    }
}

publish_schema! {
    diagnostic_types {
        link(type_export [[SkillDiagnosticObserver]] from "./catalog-diagnostics.ts");
    }
}

publish_schema! {
    catalog_types {
        binding([type SkillCatalogOptions] "");
    }
}

publish_schema! {
    tool_types {
        binding([type AgentSkillOptions] ",");
        binding([type ResolvedAgentSkillOptions] ",");
    }
}
