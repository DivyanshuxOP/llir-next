# RC2 pilot and recovery draft

This is a working REL07/REL08 handoff for the unsigned local candidate. It does not authorize publication or start the seven-day pilot. The release lead must select and approve final signed bytes, identify the previous accepted release and assign independent users and reviewers first, subject to the SEC07 waiver below. Any byte change requires fresh digest-specific verification.

## Candidate and support

The [local handoff](../../dist/rc-local/README.md) records the [source ZIP](../../dist/rc-local/llir-source.zip) and [platform smoke results](../../dist/rc-local/pair-smoke.txt). The archive digests below identify the local evaluation pair.

| Artifact | SHA-256 |
|---|---|
| Windows x86-64 | `b4df28c04952d1b02e2db04f9493c7597a3fa2c407b88ae35c30c3a90d313ffa` |
| Linux x86-64 | `f5da2ceb7eaef02c58d9f305d9d699393321ce610560c3844e5c469f7243b506` |
| Source ZIP | `fec9e7dc24b07ba653814502a76416a2003d9a6200279d95ab287a2dca267166` |

| Area | Support boundary |
|---|---|
| Windows x86-64, Linux x86-64 | Primary tested compiler targets. Native program builds require the documented C toolchain and feature-specific system libraries. |
| Web and Discord | Single-node web primitives and single-shard Discord helpers. Live TLS, receiver and authorized guild checks require separate approval. |
| GPU / OpenCL | Experimental. Limited device and workload evidence; CPU fallback and availability depend on the host. No general speedup or inference support claim. |
| Android and desktop | Android remains experimental. Desktop interactive and device-specific acceptance require separate qualification. |
| Other targets | No support commitment without a separate decision and verification. |

Historical evidence includes [regression results](../../dist/rc-local/regression.md), [A3 workload](../audit/a3/counter-155bc63.md), [GPU measurements](../performance/GPU_RTX3050_PROFILE_2026-12-20.md) and the [readiness matrix](../RELEASE_READINESS_MATRIX.md). Local smoke covers extraction, temporary installation and compiling/running a sample on each target. The final snapshot contains evidence and generator changes after testing. Rebuild and verify the final approved bytes on independent clean runners before relying on the pilot.

## SEC07 waiver

The owner explicitly skipped the independent human security review for RC2. SEC07 is skipped and does not represent a security pass. Automated security checks and remediation remain required. Signing, independent pilot users, operator sign-off and other release approvals remain pending.

## Pilot record

Assign two independent users across both platforms and an independent reviewer. Record consent, contacts, previous accepted archive and rollback owner privately. Start day 1 only after C1/REL05 and prerequisite security and release checks pass on the final signed pair. Verify signatures, checksums, inventory, licenses and lockfile against trusted metadata. Rehearse tamper rejection before installation.

Use this table for each day. Record timestamps in UTC, platform, user, candidate and previous digest, command and result, incident ID and reviewer link. Each user should record installation, build, upgrade and rollback results across the two targets.

| Day | User 1 evidence | User 2 evidence | Incidents / reviewer |
|---|---|---|---|
| 1 | Pending | Pending | Pending |
| 2 | Pending | Pending | Pending |
| 3 | Pending | Pending | Pending |
| 4 | Pending | Pending | Pending |
| 5 | Pending | Pending | Pending |
| 6 | Pending | Pending | Pending |
| 7 | Pending | Pending | Pending |

Retain raw sanitized logs and tool versions. Stop promotion for unresolved P1/P2 defects, failed verification or changed bytes. The reviewer checks the full seven-day record and signs the decision. REL08 publication requires separate approval of the support matrix, incident owner, previous download and matching digests.

## Incident and recovery

1. Record incident time, affected digest, platform, symptoms and sanitized evidence. Notify the named responder through the approved channel and record acknowledgement.
2. Stop rollout and drain writes before switching a stateful service. Record the last acknowledged IDs and verify a consistent backup and its age. Preserve the original data and logs.
3. Verify the previous accepted archive and signature. Switch only the affected installation or service to the previous verified binary. For a CLI, reinstall from the verified archive using its installer and confirm the executable on PATH.
4. For a service, test readiness, health, metrics and representative requests. Reconcile acknowledged writes before reopening. Restore to a fresh host in the approved recovery drill, targeting RPO 15 minutes and RTO 10 minutes for A3. Escalate any divergence and keep writes drained.
5. Record recovery time, outcome, alert resolution and follow-up owner. Keep promotion paused until the reviewer approves remediation and repeated checks.

The same-host A3 drill and local receiver provide rehearsal evidence. Authorized external routing, certificate and secret rotation, named responder receipt and acknowledgement, fresh-host restore, final artifact qualification and W5 independent approval remain pending. Configure approved external endpoints and contacts privately and retain sanitized receipt evidence.
