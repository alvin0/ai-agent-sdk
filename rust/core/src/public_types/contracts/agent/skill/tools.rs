//! Core contract schema for `agent/skill/tools.ts`.

record! {
    exported named data AgentSkillOptions {
        #[doc = "Maximum catalog characters appended to system instructions. Defaults to 8000."]
        readonly max_catalog_chars: f64 => "maxCatalogChars", "Option::is_none";
        #[doc = "Search matches returned per call. Defaults to 12."]
        readonly search_limit: f64 => "searchLimit", "Option::is_none";
        #[doc = "Maximum resource text returned by one tool call. Defaults to 10000."]
        readonly max_whole_resource_chars: f64 => "maxWholeResourceChars", "Option::is_none";
        #[doc = "Maximum resource-manifest text returned by load_skill. Defaults to 4000."]
        readonly max_manifest_chars: f64 => "maxManifestChars", "Option::is_none";
        #[doc = "Maximum search result text returned by one tool call. Defaults to 8000."]
        readonly max_search_result_chars: f64 => "maxSearchResultChars", "Option::is_none";
        #[doc = "Maximum resource files hydrated by one search. Defaults to 32."]
        readonly max_search_resources: f64 => "maxSearchResources", "Option::is_none";
        #[doc = "Maximum resource characters inspected by one search. Defaults to 200000."]
        readonly max_search_input_chars: f64 => "maxSearchInputChars", "Option::is_none";
        #[doc = "Opt-in deadline for one skill discovery/load/read/search operation; none by default."]
        readonly operation_timeout_ms: f64 => "operationTimeoutMs", "Option::is_none";
        #[doc = "Maximum entries accepted in the merged skill catalog. Defaults to 1,024."]
        readonly max_skills: f64 => "maxSkills", "Option::is_none";
        #[doc = "Maximum serialized bytes accepted while discovering a catalog. Defaults to 4 MiB."]
        readonly max_discovery_bytes: f64 => "maxDiscoveryBytes", "Option::is_none";
    }
}

record! {
    exported named data ResolvedAgentSkillOptions {
        readonly max_catalog_chars: f64 => "maxCatalogChars";
        readonly search_limit: f64 => "searchLimit";
        readonly max_whole_resource_chars: f64 => "maxWholeResourceChars";
        readonly max_manifest_chars: f64 => "maxManifestChars";
        readonly max_search_result_chars: f64 => "maxSearchResultChars";
        readonly max_search_resources: f64 => "maxSearchResources";
        readonly max_search_input_chars: f64 => "maxSearchInputChars";
        readonly operation_timeout_ms: f64 => "operationTimeoutMs", "Option::is_none";
        readonly max_skills: f64 => "maxSkills";
        readonly max_discovery_bytes: f64 => "maxDiscoveryBytes";
    }
}

publish_schema! {
    emit {
        binding([type ToolDefinition] "");
        section();
        link(type_only [[SkillCatalog]] from "./catalog.ts");
        link(type_only [[SkillLookupOptions], [SkillSummary]] from "./definition.ts");
        section();
        item(AgentSkillOptions);
        item(ResolvedAgentSkillOptions);
    }
}
