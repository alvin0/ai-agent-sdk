// Declaration order is the ingress wire order.
layout!(ModelEntry { direct, adapter, transport, observer, scope });

layout!(EffectEntry {
    direct, accounting, observer, logger, exact, events, work, native, report, policy, limited, signal, programs
});
