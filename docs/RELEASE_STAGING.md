# Staging Aura Lens releases

Aura Lens for Apple Silicon has two independent feeds, `stable` and `experimental`. Both use the production app ID `dev.tau.auralens` and one Ed25519 public key. An experimental release still needs a Developer ID signature and an Apple notarization ticket. The separate Aura Lens DEV app cannot enter either feed.

## Check the tools offline

Run these commands from the workbench on the Mac. Use Python 3.9 or later. These example values are disposable fixtures. The preflight exits before building, signing, notarizing or uploading anything.

```sh
python3 -B scripts/test-stage-release.py
env -u AURA_RELEASE_SIGNING_KEY \
  APPLE_SIGNING_IDENTITY='Developer ID Application: Example (TEST123456)' \
  NOTARY_PROFILE=offline-placeholder \
  AURA_RELEASE_ORIGIN=https://updates.example.invalid \
  AURA_RELEASE_PUBLIC_KEY="$(python3 -c 'print("a5" * 32)')" \
  scripts/release-macos.sh --preflight
```

The tests use temporary ZIPs, simulated trust commands and a mock signer. Passing them checks the workflow and failure cases. Only a genuine signed and stapled package can pass the operator's production verification.

## Prepare a production package

Configure the protected `macos-release` runner and protected ref. The manual GitHub workflow reads these nonsecret variables.

| Variable | Required value |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | Full Developer ID Application identity ending in the ten-character team ID in parentheses |
| `NOTARY_PROFILE` | Name of the runner's preconfigured keychain profile |
| `AURA_RELEASE_ORIGIN` | Lowercase HTTPS origin, for example `https://updates.example.org`, without credentials, path, trailing slash, query or fragment |
| `AURA_RELEASE_PUBLIC_KEY` | Lowercase hex encoding of the raw 32-byte Ed25519 public key |

Keep the feed private key off the runner. The build refuses an environment with `AURA_RELEASE_SIGNING_KEY` set. The production script compiles the public settings into Lens and inserts matching settings into the Apple-signed Info.plist. It verifies the final ZIP after signing, notarization and stapling. The workflow retains that ZIP as a build artifact. It does not publish an update feed. The DEV build needs no release variables.

Use a distinct canonical numeric `major.minor.patch` version for each different build. A package must be at most 128 MiB and contain exactly one `Aura Lens.app`. The guard rejects unsafe or duplicate paths, links, unexpected roots and excessive expansion. A rollback must pass the same publisher, notarization, architecture, key and origin checks. Older packages lacking the signed feed settings cannot be used for rollback.

## Verify and stage locally

Use a trusted operator Mac with Xcode tools and OpenSSL 3. Set `AURA_APPLE_TEAM` to the expected ten-character team ID. Set the same public origin and key as the package build from an independently trusted record. The following commands assume the operator has supplied absolute paths in `RELEASE_ZIP`, `KNOWN_GOOD_ZIP` and `FEED_HISTORY`.

```sh
scripts/stage-release.py check-config
scripts/stage-release.py verify "$RELEASE_ZIP"
scripts/stage-release.py verify "$KNOWN_GOOD_ZIP"
```

These checks do not need a private key. The Mac uses codesign, lipo, stapler and Gatekeeper to verify the app. Apple's trust checks may require connectivity. Keep the ZIP unchanged after verification.

For the next step only, set `OPENSSL` to the trusted absolute OpenSSL 3 path and `AURA_RELEASE_SIGNING_KEY` to the absolute path of the matching local Ed25519 private key. Use a protected operator-owned key file with mode 0600, no links and no shared access. Keep the file outside the repository and staging tree. Never paste key bytes into commands, logs or environment variables.

Maintain one private, durable `FEED_HISTORY` directory per publisher. Back it up. Each channel uses a strictly increasing positive generation number, independent of the app version. Check existing server history before starting on another Mac. Staging enforces local history only. The numbers below are examples.

```sh
scripts/stage-release.py experimental 42 "$RELEASE_ZIP" --out "$FEED_HISTORY"
scripts/stage-release.py stable 19 "$RELEASE_ZIP" --previous "$KNOWN_GOOD_ZIP" --out "$FEED_HISTORY"
unset AURA_RELEASE_SIGNING_KEY
```

The signer validates both packages again, checks the private key against the public pin and verifies the detached signature before promoting the local generation. A rollback must have a strictly lower version than the primary package. Omit `--previous` to offer only the primary release. Retain the known-good ZIP in a trusted archive for future recovery.

## Review the staged generation

For the stable example inspect `$FEED_HISTORY/stable/19/macos-arm64/`. It contains the exact signed `manifest.json`, the raw 64-byte `manifest.sig`, and one or two `Aura-Lens-<version>-macOS-arm64.zip` files. The signature covers channel, generation, timestamps and each package's version, byte count and SHA-256. The manifest expires after 14 days.

The authorized deployment process must expose the contents at `/aura-lens/stable/macos-arm64/` or `/aura-lens/experimental/macos-arm64/` on the configured origin. Keep the generation number out of the public URL. Switch the whole directory together, preserve exact bytes and serve direct HTTPS responses without redirects. Staging performs no publication. Never expose the history directory, keys or intermediate files.

## Renew or recover

- To renew an expiring feed, stage the unchanged packages under a higher generation. Check the operator clock first.
- To offer recovery for a faulty version already in use, stage that exact release again at a higher generation with `--previous` pointing to a verified older package. Lens offers rollback only when the installed version equals the manifest's primary release. Clients on older versions can still see that faulty release as an upgrade. If the faulty version must be withdrawn, issue a corrected higher app version promptly.
- Never restore an old signed manifest or edit a staged one. Clients reject lower generations and conflicting manifests at the same generation. If a number was reserved before a failed run, inspect the cause and use a higher number.
- Lens downloads only the selected ZIP and verifies it against the signed record. The user chooses when to install the app. Rolling back the app does not restore SD card data, profiles or saves.
