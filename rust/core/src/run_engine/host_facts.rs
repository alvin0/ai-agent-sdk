// Declaration order is the ingress wire order.
layout!(StreamEntry { team, programs, runtime, lifecycle });
layout!(TurnEntry { has_tools, programs, standard, inline });
layout!(ModelEntry { direct, adapter, transport, observer, scope });

layout!(EffectEntry { direct, accounting, observer, logger, exact, events, work });
layout!(SurfaceEntry { basic, clarification, interactive });
