// BEGIN @generated public types
import type { ExperimentalCodeModeConfig } from '../tool/code-mode.ts'
import type { ModelOutputFormat, ToolChoice, NativeToolSchema, ModelModality } from '../../contract/index.ts'
import type { ReasoningEffortId as ReasoningEffort } from '../../primitives/index.ts'
import type { AgentMode } from '../mode/run-agent.ts'
import type { ToolDefinition } from '../tool/definition.ts'
import type { ContextSection } from '../context/types.ts'
import { type AgentSkillOptions, type ResolvedAgentSkillOptions, type SkillSource } from '../skill/index.ts'
import { type AgentCompactionConfig, type AgentCompactionOptions } from '../memory/compaction-config.ts'
import { type AgentMemoryConfig, type AgentMemoryConfigInput } from '../memory/memory.ts'
// END @generated public types
import {
  AgentSession,
// BEGIN @generated public types
  type AgentResumeSessionOptions,
  type AgentSessionOptions,
// END @generated public types
} from './session.ts'
import { capturedDefinition, mergeAgentDefinition } from '../../internal/rust-host/agent-definition.ts'

// BEGIN @generated public types
/**
 * Fields to hand a provider's HTTP adapter for this agent's calls: extra
 * headers, or fields deep-merged into the serialized request body. The
 * caller's value always wins, even over a field the route itself set;
 * `null` in `body` deletes a field the route set.
 */
export interface AgentProviderOptions {
  readonly headers?: Readonly<Record<string, string>>;
  readonly body?: Readonly<Record<string, unknown>>;
}

export interface AgentDefinitionInput {
  readonly experimentalCodeMode?: true | ExperimentalCodeModeConfig;
  /** Stable code-owned identity used by traces and catalogs. */
  readonly id: string;
  /** Human-readable display name; defaults to `id`. */
  readonly name?: string;
  readonly description?: string;
  /** Provider route; defaults to `codex`. */
  readonly provider?: string;
  /** Provider model id; defaults to `gpt-5.6-luna`. */
  readonly model?: string;
  /**
   * Provider reasoning effort. Omitted means no preference.
   *
   * Pure pass-through: omitted, no effort field reaches the wire request at
   * all; set, the exact string is forwarded to the provider's own effort
   * field verbatim. The SDK never validates it against a ladder or invents a
   * default — an unsupported value is the provider's rejection to make, in
   * its own error shape, not a guess this package would get stale.
   */
  readonly effort?: string;
  /** Requested output budget; omission uses the selected model's declared default/cap. */
  readonly maxTokens?: number;
  /** Overrides the model/route/runtime-defaults tiers, same precedence as `maxTokens`. */
  readonly contextWindow?: number;
  /** Overrides the model/route/runtime-defaults tiers, same precedence as `maxTokens`. */
  readonly inputModalities?: readonly ModelModality[];
  /** The agent's stable system instructions. */
  readonly instructions: string;
  /** Execution policy; defaults to `basic`. */
  readonly mode?: AgentMode;
  /** Host-executed tools owned by this definition. */
  readonly tools?: readonly ToolDefinition<any>[];
  /** Provider-executed tools such as web search or image generation. */
  readonly nativeTools?: readonly NativeToolSchema[];
  /** Inline web skills and/or lazy providers such as filesystem discovery. */
  readonly skills?: readonly SkillSource[];
  /** Optional allowlist resolved across definition and per-session skill sources. */
  readonly skillIds?: readonly string[];
  /** Progressive-disclosure catalog and resource limits. */
  readonly skillOptions?: AgentSkillOptions;
  /**
   * Model-visible context this agent always recomputes before a model round.
   *
   * Sections are platform-neutral callbacks. A filesystem-backed one (project
   * instruction files, working-tree state) is built by a platform package and
   * mounted here or per session.
   */
  readonly contextSections?: readonly ContextSection[];
  readonly toolChoice?: ToolChoice;
  /** Constrain visible model output to plain text or a named JSON Schema. */
  readonly outputFormat?: ModelOutputFormat;
  /** Model steps per prompt; defaults to 'auto' (no step ceiling). Set a number to opt in to a cap. */
  readonly maxTurns?: number | 'auto';
  /** Host tool calls per prompt; defaults to 'auto' (no cap). Set a number to opt in to a cap. */
  readonly maxToolCalls?: number | 'auto';
  /** Public progress narration policy; defaults to `auto` (caller-defined style). */
  readonly commentary?: 'auto' | 'concise' | 'off';
  /** Durable task facts injected outside compactable conversation history. */
  readonly memory?: AgentMemoryConfigInput;
  /** Automatic context checkpointing; false disables it. Defaults to enabled. */
  readonly compaction?: AgentCompactionOptions | false;
  /**
   * Extra headers/body fields for this agent's provider requests;
   * this agent's value wins where it collides with the route's own.
   */
  readonly providerOptions?: AgentProviderOptions;
}

export interface AgentDefinition {
  readonly experimentalCodeMode?: true | ExperimentalCodeModeConfig;
  readonly id: string;
  readonly name: string;
  readonly description: string | undefined;
  readonly provider: string;
  readonly model: string;
  readonly effort: ReasoningEffort | undefined;
  readonly maxTokens: number | undefined;
  readonly contextWindow: number | undefined;
  readonly inputModalities: readonly ModelModality[] | undefined;
  readonly instructions: string;
  readonly mode: AgentMode;
  readonly tools: readonly ToolDefinition<any>[];
  readonly nativeTools: readonly NativeToolSchema[];
  readonly skills: readonly SkillSource[];
  readonly skillIds: readonly string[] | undefined;
  readonly skillOptions: ResolvedAgentSkillOptions;
  readonly contextSections: readonly ContextSection[];
  readonly toolChoice: ToolChoice | undefined;
  readonly outputFormat: ModelOutputFormat | undefined;
  readonly maxTurns: number | 'auto';
  readonly maxToolCalls: number | 'auto';
  readonly commentary: 'auto' | 'concise' | 'off';
  readonly memory: AgentMemoryConfig;
  readonly compaction: AgentCompactionConfig | false;
  readonly providerOptions: AgentProviderOptions | undefined;
}

export interface DefinedAgent extends AgentDefinition {
  /** Start an isolated, multi-turn conversation for this definition. */
  createSession(options: AgentSessionOptions): AgentSession;
  /** Resume a snapshot without manually hydrating history and memory. */
  resumeSession(options: AgentResumeSessionOptions): AgentSession;
  /** Derive a definition while preserving all unspecified settings. */
  with(overrides: AgentDefinitionOverrides): DefinedAgent;
}

export type AgentDefinitionOverrides = Partial<Omit<AgentDefinitionInput, 'id'>>

export type CloneAgentOverrides = AgentDefinitionOverrides & {
  readonly id: string;
}

interface DefinedAgentValue extends AgentDefinition {}
// END @generated public types

class DefinedAgentValue implements DefinedAgent {
  constructor(input: AgentDefinitionInput) {
    Object.assign(this, capturedDefinition({ ...input }))
    Object.freeze(this)
  }

  createSession(options: AgentSessionOptions): AgentSession {
    return new AgentSession(this, options)
  }

  resumeSession(options: AgentResumeSessionOptions): AgentSession {
    return AgentSession.fromSnapshot(this, options)
  }

  with(overrides: AgentDefinitionOverrides): DefinedAgent {
    return defineAgent(mergeAgentDefinition(this, { ...overrides }))
  }
}

export function defineAgent(input: AgentDefinitionInput): DefinedAgent {
  return new DefinedAgentValue(input)
}

export function cloneAgent(source: AgentDefinition, overrides: CloneAgentOverrides): DefinedAgent {
  return defineAgent(mergeAgentDefinition(source, { ...overrides }))
}
