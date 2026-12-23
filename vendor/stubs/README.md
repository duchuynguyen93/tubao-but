# Stubs for the unused `gpui-fast` backend

gpui-kit 1.1.0 names `gpui-fast` as an optional backend. Its features use the `crate?/feature`
syntax, which makes Cargo resolve the optional crate even when it stays off. `gpui-fast` needs
`icu_properties ^2.4`, while the engine (craft-keymap -> craft-i18n) pins `~2.3`, so the
workspace would not resolve. These empty crates take its place in the resolver; nothing enables
the `gpui-fast` feature, so they are never compiled. Remove them once the two agree on a version.
