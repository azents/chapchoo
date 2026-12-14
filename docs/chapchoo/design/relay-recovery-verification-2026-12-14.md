---
title: "Cross-replica relay recovery verification"
created: 2026-12-14
tags: [relay, verification]
document_role: supporting
document_type: supporting-verification
---

# Cross-replica relay recovery verification

This local check exercises [reconnect-261214/DESIGN](reconnect-261214-relay-recovery.md)
on macOS arm64 with ten logical CPUs and 16 GiB of memory. It measures
continuity of a single busy route. It does not estimate fleet capacity.

## Procedure

Build the debug broker and exercise the reproducible protocol suite
against the disposable Redis image pinned by the repository.

```sh
(cd rust && cargo build --locked -p chapchoo-relay --bin chapchoo-relay)
bash scripts/check-change-loss.sh
```

For the separate process-loss experiment, run four such brokers with
different loopback listeners, the self-hosted role and the same isolated
Redis 8 Alpine URL. Use a fresh installation key and random lane. The
temporary driver used Node HTTP/2 and encoded the Relay.Open protocol
directly. It started with one endpoint per broker on the first pair.

1. Offer a 96-byte data frame per direction every two milliseconds, up
   to eight outstanding. Include a direction marker and a monotonically
   increasing sequence. Verify the next number before acknowledging.
2. Assert both original streams are still active at 36 seconds. Kill
   the first process, then the second at 39 seconds. Reconnect each
   endpoint to its own unused broker with its private key, received
   count and next generation. Resume from the returned count.
3. Stop producing at 43 seconds and compare sent, acknowledged and
   received counts at 45 seconds. Fail on unexpected reconnects, gaps,
   duplicates or mismatched final counts.

## Results

The debug executable with SHA-256
`5754746e04385c9031b064a7d54e770c3e8bc25232044f3f5d2799dac0e8b8bb`
transferred 19,379 frames from host to phone and 19,378 in reverse.
All 38,757 arrived in order, with one reconnect per endpoint. This run
preceded the final change to expire capacity indexes. The disposable
Redis suite verified the updated build, including legacy interoperation,
grace expiry and grant renewal.

A separate iPhone 18 Pro simulator test used the Release iOS carrier,
a local TLS ingress and a Rust Standalone host fixture. After the Mac
received a pairing claim, both brokers were killed together. The ingress
routed new connections to the remaining pair. The same pending proof
completed in 20.355 seconds including the intentional 20-second delay
before approval. The returned registration and lane matched. No existing
pairing, real account or production relay was used.
