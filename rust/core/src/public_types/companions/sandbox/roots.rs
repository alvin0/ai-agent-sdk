use super::super::super::*;

external! { data FileSystemAccess => TypeFileSystemAccess }

literals! {
    #[doc = "Where a layer came from, which decides ties at equal path specificity."]
    exported named GrantOrigin {
        Mode => "mode",
        Protected => "protected",
        Entry => "entry",
        Restriction => "restriction",
        Approval => "approval",
    }
}

record! {
    #[doc = "One subtree's access, overriding whatever the layers beneath it said."]
    exported named data GrantLayer {
        #[doc = "Absolute, normalized path whose subtree this layer governs."]
        readonly path: String => "path";
        #[doc = "Access this layer establishes for that subtree."]
        readonly access: FileSystemAccess => "access";
        #[doc = "What contributed the layer; an explicit entry outranks a generated one."]
        readonly origin: GrantOrigin => "origin";
    }
}

publish! {
    emit_0
    imports []
    items [
        GrantOrigin,
        GrantLayer,
    ]
}

record! {
    #[doc = "Optional platform inputs the caller knows and this package must not guess."]
    exported named data WritableRootOptions {
        #[doc = "Temp directories `workspace-write` may also use (e.g. the OS temp root)."]
        readonly temp_roots: ReadonlyArray<String> => "tempRoots", "Option::is_none";
        #[doc = "Whether to layer {@link PROTECTED_SUBPATHS} under every granted root."]
        readonly protect_subpaths: bool => "protectSubpaths", "Option::is_none";
        #[doc = "Absolute paths the platform hides outright — credential stores and host"]
        #[doc = "daemon sockets. Layered as `deny` above the mode grant and below any"]
        #[doc = "explicit entry, so a deployment can still reopen one deliberately while a"]
        #[doc = "tool-supplied restriction cannot widen it."]
        readonly denied_paths: ReadonlyArray<String> => "deniedPaths", "Option::is_none";
        #[doc = "Permit writes to a file whose inode carries more than one name. Off by"]
        #[doc = "default: a hard link reaching out of the workspace is otherwise invisible"]
        #[doc = "to a boundary made of paths."]
        readonly allow_aliased_writes: bool => "allowAliasedWrites", "Option::is_none";
    }
}

publish! {
    emit_1
    imports []
    items [
        WritableRootOptions,
    ]
}

record! {
    #[doc = "The write grants and re-denials one policy resolves to."]
    exported named data WritableRootSet {
        #[doc = "Subtrees that end up writable, broadest first."]
        readonly roots: ReadonlyArray<String> => "roots";
        #[doc = "Subtrees inside those roots that are not writable, in application order."]
        readonly denied: ReadonlyArray<String> => "denied";
    }
}

publish! {
    emit_2
    imports []
    items [
        WritableRootSet,
    ]
}

publish_exports! {
    emit_3 named [
        [FileSystemAccess],
        [FileSystemEntry],
    ]
}

pub mod symbols {
    symbols! {
        TypeFileSystemAccess => "FileSystemAccess",
    }
}
