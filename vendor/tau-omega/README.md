# Tau Omega dependency

Pinned to alfatreze/Tau-Omega commit 99e806429b4d4b5aff9d25513dd53ebf99a86194 (MIT, see LICENSE).
The engine source and crate manifest are unchanged. The small workspace manifest supplies inherited
package metadata for independent offline builds. Lens owns the adapter in crates/aura-lens-ops/src/batch.rs.
No shared writable database, background process or Omega installation is required.

To update, replace the engine directory and license from the same upstream revision using git archive
with paths crates/tau-engine/src, crates/tau-engine/Cargo.toml and LICENSE. Update the pin above,
verify inherited workspace metadata, review the lockfile and run Lens batch tests.
