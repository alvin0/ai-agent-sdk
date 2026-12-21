//! Core contract schema for `agent/history/image-retention.ts`.

use crate::public_types::ImageBlock;
use crate::public_types::ImageMediaType;
use crate::public_types::TextBlock;
use crate::public_types::*;

literals! {
    internal inline ImageRetentionInfoSourceKindSourceKeyValue {
        Source => "source",
    }
}

literals! {
    internal inline ImageRetentionInfoSourceKindKeyValue {
        Kind => "kind",
    }
}

literals! {
    internal inline ImageRetentionInfoDetailKeyValue {
        Detail => "detail",
    }
}

record! {
    exported named data ImageRetentionInfo {
        readonly source_kind: Index<Index<ImageBlock, ImageRetentionInfoSourceKindSourceKeyValue>,
            ImageRetentionInfoSourceKindKeyValue> => "sourceKind";
        readonly media_type: ImageMediaType => "mediaType", "Option::is_none";
        readonly detail: Index<ImageBlock, ImageRetentionInfoDetailKeyValue> => "detail", "Option::is_none";
        #[doc = "Serialized UTF-8 size of the image block, without exposing its source data."]
        readonly serialized_bytes: f64 => "serializedBytes";
    }
}

literals! {
    internal inline ImageRetentionPlaceholderPickArgument2Value {
        Type => "type",
        Text => "text",
    }
}

union! {
    exported named data ImageRetentionPlaceholder {
        String(String),
        Pick(Box<Pick<TextBlock, ImageRetentionPlaceholderPickArgument2Value>>),
    }
}

alias! {
    exported ImageRetentionPlaceholderFactory = JsFn<(Arg<symbols::Info, ImageRetentionInfo>,),
        ImageRetentionPlaceholder>;
}

literals! {
    internal inline ImageRetentionOptionsPersistValue {
        Keep => "keep",
        DropPruned => "drop-pruned",
    }
}

record! {
    #[doc = "Per-session, provider-neutral retention for inline image blocks."]
    exported named host ImageRetentionOptions {
        #[doc = "Maximum image blocks retained in any model request. Zero removes all image blocks."]
        readonly keep_latest: f64 => "keepLatest";
        #[doc = "Replace old images in snapshots and in-memory history as they age out. Defaults to 'keep'."]
        readonly persist: ImageRetentionOptionsPersistValue => "persist", "Option::is_none";
        #[doc = "Stable model-facing text. The default is identical for every pruned image."]
        readonly placeholder: ImageRetentionPlaceholderFactory => "placeholder", "Option::is_none";
    }
}

record! {
    exported named host ResolvedImageRetentionOptions {
        readonly keep_latest: f64 => "keepLatest";
        readonly persist: ImageRetentionOptionsPersistValue => "persist";
        readonly placeholder: ImageRetentionPlaceholderFactory => "placeholder";
    }
}

record! {
    exported named data ImageRetentionMetrics {
        readonly images_pruned: f64 => "imagesPruned";
        #[doc = "Serialized UTF-8 bytes removed, floored at zero when a custom placeholder is longer."]
        readonly bytes_saved: f64 => "bytesSaved";
    }
}

record! {
    exported named data ImageRetentionSnapshot extends [ImageRetentionMetrics] flatten [base: ImageRetentionMetrics] {
        readonly keep_latest: f64 => "keepLatest";
        readonly persist: ImageRetentionOptionsPersistValue => "persist";
        readonly images_retained: f64 => "imagesRetained";
        #[doc = "Cumulative images replaced in model requests (one count per request projection)."]
        readonly request_images_pruned: f64 => "requestImagesPruned";
        readonly request_bytes_saved: f64 => "requestBytesSaved";
        #[doc = "Cumulative image blocks removed from persisted history and snapshots."]
        readonly persisted_images_pruned: f64 => "persistedImagesPruned";
        readonly persisted_bytes_saved: f64 => "persistedBytesSaved";
    }
}

publish_schema! {
    emit {
        link(type_only [[ImageBlock], [ImageMediaType], [TextBlock]] from "../../message/index.ts");
        section();
        item(ImageRetentionInfo);
        item(ImageRetentionPlaceholder);
        item(ImageRetentionPlaceholderFactory);
        item(ImageRetentionOptions);
        item(ResolvedImageRetentionOptions);
        item(ImageRetentionMetrics);
        item(ImageRetentionSnapshot);
    }
}
