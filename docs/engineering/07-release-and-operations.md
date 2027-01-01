# 7. Release, deployment and recovery runbook

[Next release plan](../strategy/LLIR_NEXT.md) · [Language comparison](../strategy/COMPARISON.md) · [Open gates](../strategy/GATES.csv)

**Scope.** Use this runbook for a named release candidate and a declared support matrix. It grants no permission to publish, contact a guild, purchase API calls, change infrastructure or direct live traffic. All destructive rehearsals use disposable data. The [production tracker](../LLIR_EXECUTION_BACKLOG.csv) records approval. The [readiness matrix](../RELEASE_READINESS_MATRIX.md) and [service rollout guide](../SERVICE_ROLLOUT_GUIDE.md) provide additional scope-specific requirements.

## 1. Establish control of the candidate

Assign a release lead, build owner, independent reviewer, operator and rollback owner. Record who can halt a rollout, who can restart it and where to find the previous signed package. Have the operator verify access to recovery media from a separate host before the exercise.

- [ ] Review the exact file manifest and version, source commit, working-tree digest where applicable, dependency locks and toolchain identifiers. Exclude credentials, local services, personal data, databases and scratch output.
- [ ] Freeze targets and features. Name the exact Windows and Linux x86_64 environments. Exclude Android, GPU devices, optional modules and service claims until their own evidence passes.
- [ ] Resolve discrepancies between local and committed source. Treat an uncommitted rehearsal as development evidence. Select a clean immutable revision for promotion.
- [ ] Record open defects, impact, owner and disposition. A known silent miscompile, data loss, authorization failure, unrecoverable upgrade, supported-workload crash or other open in-scope P1/P2 blocks the affected release.
- [ ] Establish the previous compatible release and migration path. For a first release, define a clean disable and data export procedure in place of an imaginary previous version.

## 2. Build, verify and package

Run the [testing handbook](05-testing-handbook.md) on two cache-free hosted runs for each supported system. Save the dependency manifest, logs, test selections, skips, environment and timings. Confirm native compilers and libraries come from the recorded distribution. Include license and notice files. For optional dependencies test a minimal build on a machine where the optional component is absent.

**Inspect promotion behavior before pushing any version tag.** The [working-tree workflow](../../.github/workflows/ci.yml) is designed to package a matrix and release from a dependent job. It can change a draft to a published release in the same step. Until a separate authorized approval point and identity checks are demonstrated, rehearse with publishing disabled and no release write credential.

| Failure rehearsal | Required result |
|---|---|
| Windows or Linux fails after the other uploads | No publication job runs. Hosted logs show the failed matrix and skipped promotion. |
| Archive missing, empty, altered, renamed or accompanied by an unexpected file | Reject the pair before invoking any publisher. |
| Draft creation or asset upload fails | Keep assets unavailable as a public release. Inspect existing draft state before retry. |
| Checksum matches but build identity, revision or target is wrong | Reject by provenance policy. A matching checksum alone cannot detect this condition. |
| Approval or service permission absent | Artifacts remain staged and no traffic changes. |
| Candidate rebuilt after approval | Reject previous evidence for changed digests. Retest and seek approval of the new bytes. |

Use the [pair verifier](../../scripts/verify_release_pair.py) on a staged directory containing exactly the following items. Store provenance, signatures and review notes in a separate evidence location unless the verifier's file contract is deliberately extended.

```text
llirc-linux-x86_64.tar.gz
llirc-linux-x86_64.tar.gz.sha256
llirc-windows-x86_64.zip
llirc-windows-x86_64.zip.sha256
```

Record archive digest, embedded compiler digest, release version, source revision, builder identity, target, dependency bill and toolchain. Verify the signature or trusted build attestation with an independent trust policy. Bind every archived digest to the expected source and builder. Record the verifier output and separately compare independent rebuilds byte-for-byte if claiming reproducibility. Rename or retain differences for analysis instead of deleting failed artifacts. See [SLSA provenance](https://slsa.dev/spec/v1.2/provenance) and [reproducible build criteria](https://reproducible-builds.org/docs/definition/).

## 3. Install and reverse the real packages

Follow the [upgrade guide](../QUICKSTART_AND_MIGRATION_GUIDE.md) in a clean user profile, with a dedicated destination and no repository on the search path. Run source and archive installers in separate trials. Keep the trusted archive outside its destination.

1. Record the existing user PATH, unrelated executable digest, sentinel user document and any installed compiler digest. Use a test directory containing spaces and Unicode.
2. Verify downloaded bytes before executing them. Install. Invoke the resulting compiler by absolute path and verify both reported version and binary hash. Confirm the invoked path belongs to this trial.
3. Build both formats of a program importing `std/cli/args.llir`. Run it with a known argument and verify output and exit code. Check a denied capability and a failed output conversion that must preserve old bytes.
4. Interrupt a replacement in the disposable environment. A failed candidate must leave the last working installation usable. Reinstall the previous verified archive to roll back, then rebuild the same program and compare behavior.
5. Confirm a mismatched uninstall refuses removal. Remove the matching version and verify user files, unrelated programs and PATH. Document any orphaned staging file after a forced termination.
6. Have two independent pilot users across both systems repeat the public procedure. Monitor for seven days. Collect failures and support requests, including attempted recovery. Close C1 only when the real package results and required independent decisions exist.

The earlier interrupted real-compiler rehearsal is incomplete. A successful stub test does not close that item. The local installer follow-ups must be present in the material actually being tested.

## 4. Service staging and disaster recovery

Start with the [deployment operations guide](../WEB_DEPLOYMENT_OPERATIONS.md). Use the named [A3 budget](../release/A3_PILOT_LOAD_PROFILE_TEMPLATE.md). The profile's host observation is historical. Reconfirm current capacity and authorization. Keep staging isolated from existing sites, credentials, databases and process managers.

### Disposable rehearsal

With a trusted local release compiler, run the appropriate variant from the repository root.

```powershell
python scripts/staging_exercise.py --llirc .\target\release\llirc.exe
```

```sh
python3 scripts/staging_exercise.py --llirc ./target/release/llirc
```

Record what the script actually exercised. This checks a local starter flow. A real reverse proxy, a second host, certificate rotation and a remote operator remain separate requirements.

### Authorized staging sequence

1. Set up isolated DNS or a test endpoint, separate service identity, disposable database, bounded storage and redacted logging. Validate required production configuration fails closed when missing. Keep sensitive values in the designated secret store.
2. Verify certificate identity and trust, secure cookie behavior, redirect behavior, trusted forwarding boundaries and direct backend access restrictions. Exercise certificate renewal and session-secret rotation. Confirm intended old-session behavior.
3. Probe readiness and liveness independently. Simulate dependency outage and resource saturation. Alert the test receiver only. Record time of fault, detection, acknowledgement and recovery.
4. Run the [mixed-load and endurance protocols](06-performance-and-reliability.md). Check both client-observed responses and database state. Stop immediately for corruption or incorrect authorization.
5. Run the restore and rollback sequence below. Have a second operator reproduce the procedure before requesting pilot approval.

### Fresh-host recovery drill

| Stage | Action | Proof to keep |
|---|---|---|
| Seed | Use synthetic writes with unique sequence IDs and an acknowledgment ledger outside the database host. | UTC times, row counts, latest acknowledged ID and schema version. |
| Snapshot | Use the supported online backup path while writes continue. Preserve a consistent snapshot and transfer it to independent storage. | Start and finish timestamps, backup digest, retention location and successful readback. |
| Fault | In the isolated exercise mark a failure time and withdraw the test service. Start the recovery clock at service loss. | Incident time, last acknowledged write and original data retained for comparison. |
| Restore | Provision a fresh host with recorded packages and configuration. Verify snapshot identity. Restore to a new location and perform integrity, foreign-key and schema checks. | Installation time, check outputs, table counts and content digests. |
| Reconcile | Compare acknowledged IDs, missing ranges and duplicate effects. Recover authorized replayable writes with their original keys. | Last contiguous recovered time, exact lost or unresolved writes and reconciliation decision. |
| Reopen | Run authenticated synthetic reads and writes, verify persistence and readiness, then declare service recovered. | Time of successful service probe and operator acceptance. |

**RPO ≤ 15 minutes.** Measure from fault time back to the last contiguous recoverable state using the external sequence ledger. Report missing acknowledged writes even when within the budget. Use regular synthetic markers so idle time cannot be mistaken for loss. Set backup frequency with transfer delay and failed backups in mind.

**RTO ≤ 10 minutes.** Measure from simulated service loss through provisioning, restore, validation and successful service probes. Report download, provisioning, database recovery and validation times separately. A 0.43-second local SQLite test cannot establish this objective.

## 5. Pilot, halt and rollback

Before exposing users, require C1, D2, D3, W1–W4, complete applicable approvals, and the OPS07 pilot decision. Distinguish permission to start a limited pilot from permission to widen service after OPS08. Preserve a compatible rollback schema through the observation period.

- **Start small.** Use synthetic traffic first, then an approved opt-in cohort. With a single writable database, drain one writer before enabling another. Compare against a measured baseline and observe at least one complete peak cycle.
- **Watch.** Graph request arrival rate, p50/p95/p99, late and rejected requests, queue depth, active workers, CPU, RSS, DB busy time, backup age, error classes and restart count. Keep labels bounded. Never log session values, raw bodies or credentials.
- **Halt immediately** for wrong responses, unexpected access, lost writes, data mismatch or failed readiness. Stop expansion after two consecutive five-minute windows outside the approved service limits. Do not wait ten minutes for a correctness failure.
- **Recover.** Stop new admission, drain bounded work, preserve logs and snapshots, restore the known-good binary and configuration. Validate schema compatibility first. If incompatible, restore in isolation and reconcile writes before switching. Prevent simultaneous writers. Run probes and obtain operator confirmation.
- **After recovery.** Record user impact and unresolved data differences. Add a minimal regression, rerun affected gates and obtain a new decision before expanding again.

## 6. Final decision record

Use one record per supported surface. A blank required field yields Hold.

```text
Surface, version, date, supported targets and explicit exclusions
Source revision, build identities, archive and executable digests
Tracker IDs and dependency verdicts
Independent reviewer, operator, rollback owner and review date
Test commands, actual results, skips, raw logs and failure history
Performance limits, observed values and uncertainty
Recovery evidence, previous version and restoration procedure
Residual risks, severity, owner and due date
Decision [Approve / Hold / Exclude] and scope of authorization
What invalidates this decision and next inspection date
```

**After release.** Review incidents daily during the pilot. Review unresolved defects and regressions weekly, rehearse restoration and clean installs monthly, and reassess support, dependencies and public claims quarterly. If an issue affects a released version, determine the affected range, notify the authorized response owner, preserve a reproducer and qualify a corrected package. Update the support matrix, release notes, examples and public guides together.

Completion means every mandatory item for the named target has retrievable evidence, an independent decision and a tested recovery path. Keep the other surfaces' status visible. Future work resumes from [the research and decision guide](01-research-and-decisions.md) when evidence or requirements change.

---

LLIR engineering handbook · [1](01-research-and-decisions.md) · [2](02-system-architecture.md) · [3](03-engineering-principles.md) · [4](04-implementation-roadmap.md) · [5](05-testing-handbook.md) · [6](06-performance-and-reliability.md) · **7** · [Documentation index](../README.md)
