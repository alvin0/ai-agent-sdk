publish_schema! {
    mode_types {
        binding([type AgentMode] ",");
        binding([type AgentRunEvent] ",");
        binding([type AgentRunOutcome] ",");
        binding([type BasicAgentOptions] ",");
        binding([type CompletionSubmission] ",");
        binding([type DeepAgentOptions] ",");
        binding([type HumanInLoopAgentOptions] ",");
        binding([type RunAgentOptions] ",");
    }
}

publish_schema! {
    broker_types {
        binding([type InteractiveUserInputBroker] ",");
        binding([type InteractiveUserInputBrokerOptions] ",");
        binding([type UserInputAnswer] ",");
        binding([type UserInputBroker] ",");
        binding([type UserInputDecision] ",");
        binding([type UserInputOption] ",");
        binding([type UserInputQuestion] ",");
        binding([type UserInputRequest] ",");
        binding([type UserInputResponse] ",");
    }
}
