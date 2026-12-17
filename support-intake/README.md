# Aura Lens private support intake

**Off by default.** This optional service runs separately from Lens. Nothing here provisions a host or contacts a production server. The desktop app offers private reporting only when the operator sets `AURA_SUPPORT_ORIGIN` to an HTTPS origin. Unsetting it and restarting Lens disables online actions. The browser preview remains local.

## How a report travels

1. A maintainer issues a single-report invitation and sends its 64-character code through a private, authenticated conversation with the tester. The code also authorizes deletion. Keep it out of tickets, screenshots, logs and URL parameters.
2. In Help & diagnostics the tester selects optional evidence. **Preview report** shows the local export, which may contain the tester’s description.
3. **Review for private support** builds a separate preview on the Mac. It drops the description and rejects unknown keys, unrecognized event values, credentials outside the dedicated code field and oversized reports. The user sees the destination and exact JSON.
4. The tester checks the consent box and presses **Send privately**. Only this action sends the displayed JSON. The code travels in an HTTPS authorization header. Lens follows no redirects and has no automatic retries or background uploader.
5. The tester shares the returned 24-character reference with the maintainer. Only an authorized local operator can read the stored report. A reference grants no network access.
6. To delete early, choose **Delete a sent report** in Help & diagnostics and enter the original code. Confirm deletion. Files exported on the tester’s Mac are independent.

An unused code expires in 24 hours. An accepted report expires seven days after the first successful send. If a response is lost, the same code and byte-identical body return the same reference without extending the deadline. A different body requires a new invitation. Expired and deleted codes cannot create another report.

## Run a private instance

Use Python 3.11 or later on a POSIX host. Run as a dedicated service account with a private directory on an encrypted local volume. Use a valid TLS certificate chain for the configured hostname. Keep the key and database outside the source tree. No Python packages are needed.

Run from the workbench root. Supply `AURA_STORE`, `AURA_TLS_CHAIN` and `AURA_TLS_KEY` as absolute paths in the service environment.

```sh
umask 077
mkdir -p "$AURA_STORE"
chmod 700 "$AURA_STORE"
python3 -B support-intake/intake.py --store "$AURA_STORE" serve \
  --cert "$AURA_TLS_CHAIN" --key "$AURA_TLS_KEY"
```

The service binds to loopback port 9443 by default. Keep the Python listener private behind a managed HTTPS gateway with authenticated administrator access. The gateway must verify the upstream TLS certificate, preserve the request bytes, block request logging and forward only POST and DELETE on `/v1/reports`. Disable caching. Limit headers, request body size, concurrency and total request time at the gateway. The built-in rate limit counts peers seen by the service, so requests through one gateway share a quota. Do not trust client-supplied forwarding headers.

Run these commands under the same account. Each line is a separate operator action.

```sh
python3 -B support-intake/intake.py --store "$AURA_STORE" issue
python3 -B support-intake/intake.py --store "$AURA_STORE" show "$REPORT_REFERENCE"
python3 -B support-intake/intake.py --store "$AURA_STORE" purge
```

The first command prints a private code once. The second prints untrusted JSON locally. Use only a private terminal and never pipe report contents into a shell. The last removes expired records. The server purges at startup, every minute while running and before data access. Schedule the purge command independently so downtime does not extend physical storage. SQLite secure deletion is enabled. Filesystem snapshots, backup copies and exported files require separate lifecycle controls.

On a test Mac, set `AURA_SUPPORT_ORIGIN` in the Lens process environment to the operator’s lowercase, certificate-backed HTTPS origin, optionally with a non-default port. Supply only the scheme, host and optional port. Paths, credentials, query strings and fragments are rejected. Launch the signed app executable from that environment. Lens does not contact the service to discover capabilities. It makes a connection only for a confirmed send or deletion.

## Data limits and controls

- The desktop client and server share [policy.json](policy.json). The strict online subset of `aura.support.v1` has no free-text fields. [example.json](example.json) is a synthetic report. Reports are capped at 64 KiB, 24 session events, 16 log events per component and two storage checks. Only the exact preview bytes are stored.
- The service keeps a hash of each random code, an expiry time, a random reference and the body. It stores no raw code, address, user account, filenames, profile data or access log. Transient peer addresses are used for rate limiting and discarded each minute.
- At most 1,000 combined invitations and reports can be active. A database page cap provides a secondary limit. The listener accepts at most eight simultaneous workers, 12 connections per peer per minute and 120 total per minute. Excess connections close before TLS. Lens treats missing confirmation as uncertain.
- There is no public read, search or invitation endpoint. The only network operations are authenticated submission and deletion. Production requires operator access controls, disk encryption, key rotation, retention monitoring, incident handling, a published privacy notice and a private contact for users who lose their code. Provision these before enabling the origin. No hosting or legal sign-off is included.

## Local verification

```sh
python3 -B support-intake/test_intake.py -v
cargo test --locked --offline -p aura-lens-ops --features tokio/rt-multi-thread --lib -- support::intake::
cd ui
npm run check
npm test
```

The tests use synthetic data, loopback and an ephemeral certificate authority created with OpenSSL. They require no production endpoint. The macOS Rust integration test checks the actual HTTPS client against the Python service and verifies that the fixture certificate fails without the temporary test root. No trust store is modified.
