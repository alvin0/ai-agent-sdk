// Captured from the pre-removal engine in the offline parity tests.
// Concurrent callback ordering for exclusiveTools is asserted separately.

export const exclusiveTools = {
  text: 'Finished tools.',
  toolResults: [
    {
      type: 'tool-result',
      toolCallId: 'tool-0',
      content: [ { type: 'text', text: 'record: first' } ],
      isError: false
    },
    {
      type: 'tool-result',
      toolCallId: 'tool-1',
      content: [ { type: 'text', text: 'record: second' } ],
      isError: false
    }
  ],
  providerRequests: [
    {
      system: 'Read local records.\n' +
        '\n' +
        'Work as a bounded tool-using agent. Use available tools proactively when they materially improve correctness. Stay within the configured iteration budget, then give the best final answer supported by the gathered results.',
      messages: [
        {
          role: 'user',
          source: { kind: 'app', producer: 'agent-task-memory' },
          content: [
            {
              type: 'text',
              text: '<task-memory>\n' +
                'Retained context is background from earlier work. Newer user messages supersede conflicting objectives or constraints below. Follow the latest request and its output format.\n' +
                '- objective [original-objective]: "Read results."\n' +
                '</task-memory>'
            }
          ]
        },
        {
          role: 'user',
          source: { kind: 'user' },
          content: [ { type: 'text', text: 'Read results.' } ]
        }
      ]
    },
    {
      system: 'Read local records.\n' +
        '\n' +
        'Work as a bounded tool-using agent. Use available tools proactively when they materially improve correctness. Stay within the configured iteration budget, then give the best final answer supported by the gathered results.',
      messages: [
        {
          role: 'user',
          source: { kind: 'app', producer: 'agent-task-memory' },
          content: [
            {
              type: 'text',
              text: '<task-memory>\n' +
                'Retained context is background from earlier work. Newer user messages supersede conflicting objectives or constraints below. Follow the latest request and its output format.\n' +
                '- objective [original-objective]: "Read results."\n' +
                '</task-memory>'
            }
          ]
        },
        {
          role: 'user',
          source: { kind: 'user' },
          content: [ { type: 'text', text: 'Read results.' } ]
        },
        {
          role: 'assistant',
          source: { kind: 'model', provider: 'offline', model: 'gpt-6-luna' },
          content: [
            {
              type: 'tool-call',
              id: 'tool-0',
              name: 'lookup',
              arguments: '{"row":"first","parallel":true}'
            },
            { type: 'tool-call', id: 'tool-1', name: 'lookup', arguments: '{"row":"second"}' }
          ]
        },
        {
          role: 'user',
          source: { kind: 'tool', callId: 'tool-0' },
          content: [
            {
              type: 'tool-result',
              toolCallId: 'tool-0',
              content: [ { type: 'text', text: 'record: first' } ],
              isError: false
            }
          ]
        },
        {
          role: 'user',
          source: { kind: 'tool', callId: 'tool-1' },
          content: [
            {
              type: 'tool-result',
              toolCallId: 'tool-1',
              content: [ { type: 'text', text: 'record: second' } ],
              isError: false
            }
          ]
        }
      ]
    }
  ],
  termination: { kind: 'completed' },
  turn: { steps: 2, toolCalls: 2, usage: { inputTokens: 40, outputTokens: 20, totalTokens: 60 } }
}

export const toolFailures = {
  text: 'Finished tools.',
  toolResults: [
    {
      type: 'tool-result',
      toolCallId: 'tool-0',
      content: [
        {
          type: 'text',
          text: "[MALFORMED_ARGUMENTS] arguments were not valid JSON: Expected property name or '}' in JSON at position 1 (line 1 column 2)"
        }
      ],
      isError: true
    },
    {
      type: 'tool-result',
      toolCallId: 'tool-1',
      content: [ { type: 'text', text: '[MISSING_ROW] record unavailable' } ],
      isError: true
    },
    {
      type: 'tool-result',
      toolCallId: 'tool-2',
      content: [ { type: 'text', text: '[UNKNOWN_TOOL] no tool named "unknown" is available' } ],
      isError: true
    }
  ],
  timeline: [ 'parse missing', 'begin missing', 'end missing' ],
  providerRequests: [
    {
      system: 'Read local records.\n' +
        '\n' +
        'Work as a bounded tool-using agent. Use available tools proactively when they materially improve correctness. Stay within the configured iteration budget, then give the best final answer supported by the gathered results.',
      messages: [
        {
          role: 'user',
          source: { kind: 'app', producer: 'agent-task-memory' },
          content: [
            {
              type: 'text',
              text: '<task-memory>\n' +
                'Retained context is background from earlier work. Newer user messages supersede conflicting objectives or constraints below. Follow the latest request and its output format.\n' +
                '- objective [original-objective]: "Read results."\n' +
                '</task-memory>'
            }
          ]
        },
        {
          role: 'user',
          source: { kind: 'user' },
          content: [ { type: 'text', text: 'Read results.' } ]
        }
      ]
    },
    {
      system: 'Read local records.\n' +
        '\n' +
        'Work as a bounded tool-using agent. Use available tools proactively when they materially improve correctness. Stay within the configured iteration budget, then give the best final answer supported by the gathered results.',
      messages: [
        {
          role: 'user',
          source: { kind: 'app', producer: 'agent-task-memory' },
          content: [
            {
              type: 'text',
              text: '<task-memory>\n' +
                'Retained context is background from earlier work. Newer user messages supersede conflicting objectives or constraints below. Follow the latest request and its output format.\n' +
                '- objective [original-objective]: "Read results."\n' +
                '</task-memory>'
            }
          ]
        },
        {
          role: 'user',
          source: { kind: 'user' },
          content: [ { type: 'text', text: 'Read results.' } ]
        },
        {
          role: 'assistant',
          source: { kind: 'model', provider: 'offline', model: 'gpt-6-luna' },
          content: [
            { type: 'tool-call', id: 'tool-0', name: 'lookup', arguments: '{invalid' },
            { type: 'tool-call', id: 'tool-1', name: 'lookup', arguments: '{"row":"missing"}' },
            { type: 'tool-call', id: 'tool-2', name: 'unknown', arguments: '{}' }
          ]
        },
        {
          role: 'user',
          source: { kind: 'tool', callId: 'tool-0' },
          content: [
            {
              type: 'tool-result',
              toolCallId: 'tool-0',
              content: [
                {
                  type: 'text',
                  text: "[MALFORMED_ARGUMENTS] arguments were not valid JSON: Expected property name or '}' in JSON at position 1 (line 1 column 2)"
                }
              ],
              isError: true
            }
          ]
        },
        {
          role: 'user',
          source: { kind: 'tool', callId: 'tool-1' },
          content: [
            {
              type: 'tool-result',
              toolCallId: 'tool-1',
              content: [ { type: 'text', text: '[MISSING_ROW] record unavailable' } ],
              isError: true
            }
          ]
        },
        {
          role: 'user',
          source: { kind: 'tool', callId: 'tool-2' },
          content: [
            {
              type: 'tool-result',
              toolCallId: 'tool-2',
              content: [ { type: 'text', text: '[UNKNOWN_TOOL] no tool named "unknown" is available' } ],
              isError: true
            }
          ]
        }
      ]
    }
  ],
  termination: { kind: 'completed' },
  turn: { steps: 2, toolCalls: 1, usage: { inputTokens: 40, outputTokens: 20, totalTokens: 60 } }
}

export const toolHooks = {
  result: {
    text: 'Finished tools.',
    toolResults: [
      {
        type: 'tool-result',
        toolCallId: 'tool-0',
        content: [ { type: 'text', text: 'record: one' } ],
        isError: false
      }
    ],
    timeline: [ 'parse one', 'begin one', 'end one' ],
    providerRequests: [
      {
        system: 'Read local records.\n' +
          '\n' +
          'Work as a bounded tool-using agent. Use available tools proactively when they materially improve correctness. Stay within the configured iteration budget, then give the best final answer supported by the gathered results.',
        messages: [
          {
            role: 'user',
            source: { kind: 'app', producer: 'agent-task-memory' },
            content: [
              {
                type: 'text',
                text: '<task-memory>\n' +
                  'Retained context is background from earlier work. Newer user messages supersede conflicting objectives or constraints below. Follow the latest request and its output format.\n' +
                  '- objective [original-objective]: "Read results."\n' +
                  '</task-memory>'
              }
            ]
          },
          {
            role: 'user',
            source: { kind: 'user' },
            content: [ { type: 'text', text: 'Read results.' } ]
          }
        ]
      },
      {
        system: 'Read local records.\n' +
          '\n' +
          'Work as a bounded tool-using agent. Use available tools proactively when they materially improve correctness. Stay within the configured iteration budget, then give the best final answer supported by the gathered results.',
        messages: [
          {
            role: 'user',
            source: { kind: 'app', producer: 'agent-task-memory' },
            content: [
              {
                type: 'text',
                text: '<task-memory>\n' +
                  'Retained context is background from earlier work. Newer user messages supersede conflicting objectives or constraints below. Follow the latest request and its output format.\n' +
                  '- objective [original-objective]: "Read results."\n' +
                  '</task-memory>'
              }
            ]
          },
          {
            role: 'user',
            source: { kind: 'user' },
            content: [ { type: 'text', text: 'Read results.' } ]
          },
          {
            role: 'assistant',
            source: { kind: 'model', provider: 'offline', model: 'gpt-6-luna' },
            content: [ { type: 'tool-call', id: 'tool-0', name: 'lookup', arguments: '{"row":"one"}' } ]
          },
          {
            role: 'user',
            source: { kind: 'tool', callId: 'tool-0' },
            content: [
              {
                type: 'tool-result',
                toolCallId: 'tool-0',
                content: [ { type: 'text', text: 'record: one' } ],
                isError: false
              }
            ]
          }
        ]
      }
    ],
    termination: { kind: 'completed' },
    turn: { steps: 2, toolCalls: 1, usage: { inputTokens: 40, outputTokens: 20, totalTokens: 60 } }
  },
  hookCalls: [
    [ 1, 1, [ 'user' ] ],
    [ { toolName: 'lookup', toolCallId: 'tool-0', isError: false } ],
    [ 2, 1, [ 'user', 'assistant', 'tool-call', 'tool-result' ] ]
  ]
}

export const streamFailure = {
  text: 'Retried',
  reason: { kind: 'completed' },
  steps: 2,
  calls: 2,
  receipts: [
    {
      step: 1,
      consecutiveFailures: 1,
      retries: 0,
      failure: { message: 'Try again', code: 'SERVER' },
      history: [ 'user' ]
    }
  ],
  history: [
    { role: 'user', content: [ { type: 'text', text: 'Read the report.' } ] },
    { role: 'assistant', content: [ { type: 'text', text: 'Retried', phase: 'final-answer' } ] }
  ]
}

export const postTool = {
  order: [
    'first-start',
    'second-start',
    'outer:first:false',
    'inner:first',
    'next-returned:first',
    'decision:replace',
    'outer:second:false',
    'inner:second',
    'next-returned:second',
    'decision:accept'
  ],
  receipts: [
    [ 'first', false, [ { type: 'text', text: 'Reviewed first.' } ] ],
    [ 'second', false, [ { type: 'text', text: 'second value' } ] ]
  ]
}

export const compactedJournal = {
  selected: [ 1, 2, 3, 4, 5 ],
  estimated: [ 2240, 866 ],
  forms: [
    [ 'user', 'append' ],
    [ 'assistant', 'append' ],
    [ 'user', 'append' ],
    [ 'assistant', 'append' ],
    [ 'user', 'append' ],
    [ 'assistant', 'append' ],
    [ 'compaction-start', 'append' ],
    [ 'compaction-summary', 'append' ],
    [ 'user', { op: 'replace', from: 1, to: 5, targets: [ 1, 2, 3, 4, 5 ] } ],
    [ 'compaction-end', 'append' ]
  ],
  summaries: [
    [
      [
        'user',
        [
          {
            type: 'text',
            text: '<task-memory>\n' +
              'Retained context is background from earlier work. Newer user messages supersede conflicting objectives or constraints below. Follow the latest request and its output format.\n' +
              '- objective [original-objective]: "Record the first finding."\n' +
              '</task-memory>'
          }
        ]
      ],
      [ 'user', [ { type: 'text', text: 'Record the first finding.' } ] ],
      [
        'assistant',
        [
          {
            type: 'text',
            text: 'Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. '
          }
        ]
      ],
      [ 'user', [ { type: 'text', text: 'Record the second finding.' } ] ],
      [
        'assistant',
        [
          {
            type: 'text',
            text: 'Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. Observation from the audit. '
          }
        ]
      ],
      [ 'user', [ { type: 'text', text: 'Record the last finding.' } ] ],
      [
        'user',
        [
          {
            type: 'text',
            text: 'You are performing a CONTEXT CHECKPOINT COMPACTION for a long-running AI agent task.\n' +
              'Condense the conversation above into a handoff that lets another model continue without forgetting the original purpose.\n' +
              '\n' +
              'Output exactly these Markdown sections, in order, using terse bullets. Write "(none)" for an empty section.\n' +
              '## Primary Request and Intent\n' +
              '## Progress and Completed Work\n' +
              '## Decisions and Rationale\n' +
              '## Constraints and User Preferences\n' +
              '## Important Files, Symbols, and Evidence\n' +
              '## Errors and Failed Approaches\n' +
              '## Pending Work\n' +
              '## Current Work\n' +
              '## Next Step\n' +
              '## Critical Context\n' +
              '\n' +
              'Preserve exact paths, identifiers, commands, error strings, numeric limits, and user corrections when they matter.\n' +
              'Under Important Files, mark relevant files as inspected or modified and preserve the exact declarations or findings needed next.\n' +
              'Under Current Work, record the last successful tool action, the latest verification result, and whether any edit is still partial.\n' +
              'Under Next Step, name one direct edit or command. Do not recommend rereading an unchanged file whose relevant contents are already recorded.\n' +
              'Do not reveal hidden chain-of-thought. Record only public progress, observed evidence, decisions, and actionable context.\n' +
              'If an earlier <compacted-summary> exists, merge still-valid facts with newer information and drop stale facts.\n' +
              'Output only the checkpoint. Do not call tools and do not acknowledge the compaction.'
          }
        ]
      ]
    ]
  ]
}
