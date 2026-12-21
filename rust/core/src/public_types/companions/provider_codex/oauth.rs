publish_exports! {
    emit_0 bindings [
        [type CodexBrowserAuthorization],
        [type CodexBrowserAuthorizationOptions],
        [type CodexBrowserCallback],
    ]
}

publish_exports! {
    emit_1 named [
        [RefreshFailureKind],
    ] from "./oauth-errors.ts"
}

publish_exports! {
    emit_2 named [
        [CodexOAuthOptions],
        [GetCodexTokensOptions],
        [CodexDeviceCode],
        [CodexLoginProgress],
        [CodexLoginResult],
    ] from "./oauth-types.ts"
}
