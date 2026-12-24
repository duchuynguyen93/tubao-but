# Vendored from WordCraft

- Source: <https://github.com/storytold/wordcraft>, tag v0.21.0, commit `261c6192`.
- License: MIT OR Apache-2.0, see `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `ATTRIBUTION.md`.
  The bundled fonts carry their own OFL files in `assets/fonts/`.
- Copied: `crates/{geom,doc,fonts,layout,docx,docbin,formats,render,pdf,engine,mcp,control-key}`
  and `assets/fonts/`. Not copied: the UI, apps, validation, Zotero, xtask, brand material.
- The WordCraft and ArtCraft names and logos are not used to name or brand this app.

## Changes

- `crates/mcp/src/server.rs`, `crates/mcp/src/lib.rs`: added `Brand` and `Server::branded`, so the
  server introduces itself with the host app's name, instructions and version, leaves out the tools
  the host has no use for, and replaces "WordCraft" in tool descriptions. `Server::new` behaves as
  before.
- `crates/engine/src/session/layout.rs`: `preview_layout` also copies the formatting waiting at the
  caret (`pending`, `pending_at`), so a preview of typed text is formatted as the typed text will be.
  Its test is in `crates/engine/src/tests.rs`. No other source file is changed.
- `rustfmt.toml`: copy of upstream's, so these files keep their formatting.

## Outside this folder

- The workspace `Cargo.toml` carries upstream's `[workspace.dependencies]` (without the UI ones) and
  the `krilla` and `hayro-*` patches; `Cargo.lock` started from upstream's.
- `vendor/stubs/` keeps the resolver away from a version conflict, see its README.
