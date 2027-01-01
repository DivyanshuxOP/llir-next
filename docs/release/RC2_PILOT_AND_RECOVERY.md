# RC2 pilot and recovery draft

The owner approved **unsigned RC2** and waived the friends’ test reports and the formal seven-day pilot (REL07). No pilot results are claimed. The web service pilot and scheduled sanitizer checks remain separate. Repeat verification if any artifact changes.

## Candidate and support

The [latest verification record](../../dist/rc-latest/verification.md) covers both platform archives, the source snapshot and the rebuilt test kit. These digests identify the unsigned evaluation artifacts.

| Artifact | SHA-256 |
|---|---|
| Windows x86-64 | `8d4006bb3d31f4af20f94bdfb99f8f1cede17cca0dceac46138c5332ada7db7d` |
| Linux x86-64 | `2e263339e7bb7386a48fffc3a70f2ff501f3dec3a65464d351f4164f71fb004a` |
| Source ZIP | `feffe6ec4a085130521b386a08349c6e1deb5b7e26bc04e529984aec878e6431` |
| [Tester kit](../../dist/rc-latest/LLIR-Production-Test-Kit.zip) | `e840da9cb9f050ff3f9cc5f6b37c010f272b99bd65762bee133b74649b172a19` |
| SBOM | `37d3f4dde67107f4a1d5d30ab77d05ec74654e9d061a3ffb2a7570a25ff74ee2` |

Use the [previous local candidate pair](../../dist/rc-local/README.md) as rehearsal rollback inputs, after checking its archived digests. Identify and verify the approved rollback pair before recommending it.

| Area | Support boundary |
|---|---|
| Windows x86-64, Linux x86-64 | Primary tested compiler targets. Native program builds require the documented C toolchain and feature-specific system libraries. |
| Web and Discord | Single-node web primitives and single-shard Discord helpers. Live TLS, receiver and authorized guild checks require separate approval. |
| GPU / OpenCL | Experimental. Limited device and workload evidence; CPU fallback and availability depend on the host. No general speedup or inference support claim. |
| Android and desktop | Android remains experimental. Desktop interactive and device-specific acceptance require separate qualification. |
| Other targets | No support commitment without a separate decision and verification. |

Historical evidence includes [regression results](../../dist/rc-local/regression.md), [GPU measurements](../performance/GPU_RTX3050_PROFILE_2026-12-20.md) and the [readiness matrix](../RELEASE_READINESS_MATRIX.md). The latest archive smoke covers extraction, temporary installation and compiling and running a sample on Windows and WSL. The full extracted tester kit passed on both. The source snapshot was refreshed after the kit generator changed. Rebuild and verify the final approved artifacts on independent clean runners before promotion.

## SEC07 waiver

The owner explicitly skipped the independent human security review for RC2. SEC07 is skipped and does not represent a security pass. The owner also chose an unsigned release and waived the two friends' kit reports. Automated security checks and remediation remain required. Web operator sign-off remains pending.

## Verification and support

Verify checksums, dependency inventory, licenses and lockfile against trusted metadata. Rehearse tamper rejection before installation. Retain sanitized logs and tool versions. Stop promotion for unresolved P1/P2 defects, failed verification or changed bytes. For REL08, confirm the support matrix, incident owner, rollback download and matching digests before publication.

## Incident and recovery

1. Record incident time, affected digest, platform, symptoms and sanitized evidence. Notify the named responder through the approved channel and record acknowledgement.
2. Stop rollout and drain writes before switching a stateful service. Record the last acknowledged IDs and verify a consistent backup and its age. Preserve the original data and logs.
3. Verify the previous accepted archive against its approved checksum and any applicable signature. Switch only the affected installation or service to the previous verified binary. For a CLI, reinstall from the verified archive using its installer and confirm the executable on PATH.
4. For a service, test readiness, health, metrics and representative requests. Reconcile acknowledged writes before reopening. Restore to a fresh host in the approved recovery drill, targeting RPO 15 minutes and RTO 10 minutes for A3. Escalate any divergence and keep writes drained.
5. Record recovery time, outcome, alert resolution and follow-up owner. Keep promotion paused until the reviewer approves remediation and repeated checks.

The latest [Oracle A3 drill](../audit/a3/write-reuse-qualification.md) passed the isolated workload, same-host restore and distinct-binary rollback. The [separate Discord drill](../audit/a3/discord-receipts.md) confirmed user receipt of all four staging messages. The full workload drill did not send external alerts. Authorized external routing, certificate and secret rotation, formal named responder records, fresh-host restore, final artifact qualification and W5 independent approval remain pending. Configure approved external endpoints and contacts privately and retain sanitized receipt evidence.
