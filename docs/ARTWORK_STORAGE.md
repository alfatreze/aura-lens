# Artwork storage on the Mac

Open **Files & settings → Artwork storage** or **Library → Manage covers → On this Mac**. Storage is shared across cards in this Lens installation. The web preview has no access to the Mac cache.

- **Retry missing** clears the selected source’s failed lookup records. Lens can try those items again as you browse, without waiting 24 hours. Successful downloads stay available.
- **Refresh** removes a cover source’s downloaded copies, including associated details. Visible covers reload and other items return as you browse online.
- **Clear** removes one source’s downloads. **Clear all downloads** removes the managed artwork cache. Both ask first. Already displayed artwork may stay visible until the view changes.
- The **storage limit** defaults to 256 MiB. Choose from 64, 128, 256, 512 or 1,024 MiB. A reduction that requires cleanup asks for confirmation. Lens removes the oldest downloads first. Writes that exceed the cap trim to 95% of the limit to leave room for subsequent requests.

## Scope and safeguards

The meter sums file lengths, including small failure markers. Disk allocation can differ. The app scans known cover names in the DS and 3DS folders of `downloads/display-covers-v1` and URL digests in `downloads/previews-v1`. Previews are grouped by Wikipedia, Nintendo Life, the eShop archive and Libretro. Previously downloaded URL digests appear under **Earlier downloads** until an exact URL match identifies the source.

Management commands accept fixed actions, providers and limit choices. Cleanup skips linked files and unexpected names, rejects linked storage directories and leaves the card, original artwork, saves, profiles, backups and installer packages alone. The local policy file records the limit and a generation number. Cache writes from before a cleanup are discarded. Inspection and cleanup run on a background worker.

## Verification

Run the following from the workbench root. Tests use disposable directories and synthetic downloads.

```sh
cargo test --locked --offline -p aura-lens-ops --lib -- art_cache::tests details::tests display_art::tests
(cd ui && npm run check && npm test)
```

## Desktop startup measurement

On 18 December 2026, a synthetic comparison on macOS 27.2.1 ARM64 measured the startup work in the JS bundle up to the initial Svelte mount. Both production Vite builds used `lens-dev` mode. The baseline was the unchanged pre-improvement preview. The candidate was a workbench snapshot during integration.

| Vite entry | JS bytes | CSS bytes | Median | 90th percentile |
| --- | ---: | ---: | ---: | ---: |
| Baseline `index-JzZ5ieK0.js` | 737,684 | 102,662 | 11.83 ms | 12.26 ms |
| Candidate `index-CdI8YIo4.js` | 764,689 | 107,239 | 12.42 ms | 12.72 ms |

Each trial creates a fresh JavaScriptCore context with minimal DOM stubs. The timer covers passing the JS source to JavaScriptCore, parsing and module initialization through the lookup of the Svelte mount target. The script alternates run order, discards two warmups per build and reports nearest-rank percentiles. It expects exactly one JS and one CSS asset per build and stops if the mount target is never requested.

The observed median increase was about 0.59 ms. That alone gives little reason to split the bundle. This benchmark excludes disk reads, CSS processing, Svelte rendering, WebKit process startup, Tauri IPC and card inspection. An offscreen WebKit test could not start in the sandbox. Profile native launch through first usable card view before making a decision about splitting.

To repeat on macOS, point `BASELINE` at a trusted, previously built Vite directory, then run these commands from the workbench root. The script executes the provided JS locally.

```sh
: "${BASELINE:?Set BASELINE to a trusted Vite build directory}"
bench=$(mktemp -d)
(cd ui && npm run build -- --mode lens-dev --outDir "$bench/dev")
swiftc -swift-version 6 -module-cache-path "$bench/modules" scripts/benchmark-front-end.swift -o "$bench/startup"
"$bench/startup" "$BASELINE" "$bench/dev" 60
```
