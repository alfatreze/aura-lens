# Homebrew compatibility in Lens DEV

The Community installer checks the downloaded bytes before showing its final review. Card and Air Sync transfers use the same Rust policy. The UI displays **Signed rule matched** only when the SHA-256, GitHub repository, release tag and asset filename match a reviewed entry. A changed file under a pinned release, reused bytes under another identity, conflicting model rules or a broken policy blocks the transfer. Releases without a pin show **Estimated compatibility** and retain the existing checks. A broader signed rule cannot relax stricter requirements from the catalog or a DSi-only header.

The signature authenticates Lens's review of the target family. It does not certify the publisher, safety or hardware testing. GitHub's published checksum, when present, is checked separately. Transfer still requires a valid executable, matching destination and user confirmation. Recovery of interrupted transfers uses the existing journal.

The initial community entry covers `mtheall/ftpd` v3.2.1, `ftpd.cia` only. The cached GitHub release identity, 3DS application title ID `000400000beef500` and Universal-DB metadata support the 3DS family assignment. No physical device was tested. The separate `dedicated` list reserves exact bundled Aura and Lumen binaries for their own workflows, including when renamed. It retains older hashes across build refreshes.

## Maintaining the list offline

From the workbench, run `python3 scripts/homebrew-compatibility.py --verify` to check the signature and current dedicated routes against the pack provenance. The native tests also check schema validity, collisions and enforcement.

Before pinning a release, review the original artifact, project requirements and source identity. Preserve its exact asset name. Use `3ds`, `old` or `new` for CIA and 3DSX packages, and `ds` or `dsi` for NDS files. Set `AURA_DEV_KEY` to the private key path outside the repository with mode 0600. The signer requires OpenSSL. Run the relevant update command, then both checks.

```sh
# Add one reviewed release.
python3 scripts/homebrew-compatibility.py --add-release "$REVIEWED_BINARY" \
  --repo "$OWNER_PROJECT" --tag "$RELEASE_TAG" --target "$HARDWARE" --key "$AURA_DEV_KEY"

# Refresh dedicated pins after rebuilding and updating packs/PROVENANCE.json.
python3 scripts/homebrew-compatibility.py --refresh-bundled --key "$AURA_DEV_KEY"

python3 scripts/homebrew-compatibility.py --verify
cargo test --locked --offline -p aura-lens-ops --lib homebrew:: -- --test-threads=1
```

Review and ship `rules.json` and `rules.sig` together in `crates/aura-lens-ops/src/homebrew/compatibility/`. Lens embeds both and the public key at compile time. The signature is RSA-2048 PKCS#1 v1.5 with SHA-256 over `aura.lens.homebrew.v1\n` followed by the exact JSON bytes. This DEV build uses the Aura DEV public key. Configure and sign with a production trust root before public distribution.
