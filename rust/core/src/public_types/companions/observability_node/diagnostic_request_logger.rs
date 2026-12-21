use super::super::super::*;
use super::super::observability_node::diagnostic_wire_logger::ProviderWireLogger;

external! { host Date => TypeDate }

record! {
    #[doc = "Minimum structural input accepted from an HTTP provider request logger."]
    exported named data ProviderRequestLogLike {
        readonly provider: String => "provider";
        readonly timestamp: String => "timestamp";
    }
}

literals! {
    internal inline DailyJsonlRequestLoggerOptionsContent {
        Full => "full",
    }
}

literals! {
    internal inline DailyJsonlRequestLoggerOptionsCalendar {
        Local => "local",
        Utc => "utc",
    }
}

record! {
    exported named host DailyJsonlRequestLoggerOptions {
        readonly root_dir: String => "rootDir", "Option::is_none";
        readonly content: DailyJsonlRequestLoggerOptionsContent => "content";
        readonly allow_wire_bodies: Bool<true> => "allowWireBodies";
        readonly now: JsFn<(), Date> => "now", "Option::is_none";
        #[doc = "@deprecated Unique diagnostic files always use a UTC date."]
        readonly calendar: DailyJsonlRequestLoggerOptionsCalendar => "calendar", "Option::is_none";
    }
}

literals! {
    internal inline DailyJsonlRequestLoggerShapePart2Argument2 {
        Shutdown => "shutdown",
    }
}

alias! {
    exported DailyJsonlRequestLogger =
        And<
            Paren<JsFn<(Arg<symbols::Record, ProviderRequestLogLike>,), Promise<Void>>>,
            Pick<ProviderWireLogger, DailyJsonlRequestLoggerShapePart2Argument2>,
        >;
}

publish! {
    emit_0
    imports []
    items [
        ProviderRequestLogLike,
        DailyJsonlRequestLoggerOptions,
        DailyJsonlRequestLogger,
    ]
}

pub mod symbols {
    symbols! {
        Record => "record",
        TypeDate => "Date",
    }
}
