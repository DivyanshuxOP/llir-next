# Remaining release and ecosystem gates

[Next release plan](../strategy/LLIR_NEXT.md) · [Language comparison](../strategy/COMPARISON.md) · [Open gates](../strategy/GATES.csv)

## Completed fixed-route soak

The [full log](../performance/oracle-churn-2026-12-20-final.txt) records 86,400.2 seconds, 90,914,500 successful HTTP-status observations, 1,052.2 requests/s and 30.4% of one CPU core. The checker passed with 287 interval reports, 2.37 MiB first- and last-hour median RSS and zero reported growth. The sampled p99 was 73.724 ms, above the A3 50 ms target. This was a two-client fixed-route churn test, so it cannot qualify A3 mixed traffic. The load generator exited and the isolated soak server was stopped after verifying its process identity.

## Isolated Oracle staging rehearsal

The [TLS drill](../../scripts/qualify_tls_staging.py) ran on `dzai` in a separate directory using a private Nginx prefix, loopback ports, a temporary certificate and synthetic SQLite data. System Nginx configuration and the existing site were left unchanged. The drill verified trusted TLS, rejection by the default trust store, local alert receipt, SQLite integrity, restart using the restored database and restart using the original database. It used a local alert receiver and a fresh directory on the same host. A fresh-host restore, real alert receiver, certificate renewal and operator approval remain outstanding.

The [mixed-load smoke harness](../../scripts/staging_mixed_load.py) failed its 100 requests/s five-second trial on the shared host. Of 500 offered requests, 489 completed and 11 were dropped. Scheduled-arrival p50/p95/p99 were approximately 47/161/263 ms. This trial includes the generator and TLS proxy on the same host as the application and the existing soak. It uses issue tracker routes, which lack the A3 static route. Generator saturation and connection behavior need investigation before a 30-minute qualification. No production capacity claim follows from this run.

### Follow-up without concurrent soak

After stopping the completed soak, the same loopback TLS drill passed five-second smoke trials at both rates. A subsequent 30-second trial at each rate produced the following results. All offered requests completed with zero errors and zero drops.

| Offered rate | Completed | p50 | p95 | p99 |
|---|---:|---:|---:|---:|
| 100 requests/s | 3,000 | 1.86 ms | 7.48 ms | 15.02 ms |
| 150 requests/s | 4,500 | 2.11 ms | 8.83 ms | 18.98 ms |

The TLS, backup integrity, restore, local alert and rollback checks also passed. Reduced contention is a plausible explanation for the earlier result. The runs do not isolate CPU, proxy and application costs or establish causation. The generator and proxy still share the application host. These are short trials with a different route mix from A3. The 30-minute peak cycle, independent load host, real alert delivery and operator approval remain open.

Repeat from the isolated staging directory with a freshly compiled `issue_tracker` and both scripts together.

```sh
python3 qualify_tls_staging.py --load-seconds 30
```

For additional timing, add `--diagnostics`. A separate ten-second run at each rate completed all 2,500 requests. Across 2,503 proxy samples including health checks, proxy and upstream p99 were both 19 ms at Nginx's millisecond resolution. Generator scheduler lag p99 was 5.13 ms at 100 requests/s and 30.14 ms at 150 requests/s. Client scheduled-arrival p99 reached 64.02 ms at 150 requests/s. These aggregate timings cannot be subtracted to attribute individual requests. Measure on an independent generator before tuning the application.

### Direct and proxied resource comparison

The diagnostic mode now runs direct loopback HTTP and TLS through the private proxy at each rate. It samples Linux process CPU and RSS during each phase. A 15-second-per-phase run completed all 7,500 requests without errors or drops.

| Rate and path | Scheduled p99 | Scheduler lag p99 | LLIR CPU | LLIR peak sampled RSS | Nginx CPU |
|---|---:|---:|---:|---:|---:|
| 100/s direct | 22.17 ms | 1.77 ms | 8.39% | 4.48 MiB | 0% |
| 100/s TLS | 15.19 ms | 4.62 ms | 11.45% | 4.89 MiB | 3.93% |
| 150/s direct | 15.48 ms | 2.20 ms | 15.51% | 4.89 MiB | 0% |
| 150/s TLS | 24.17 ms | 12.63 ms | 17.76% | 5.63 MiB | 4.99% |

CPU is relative to one core. RSS peaks are sampled at 250 ms intervals. Across proxied requests, Nginx reported p99 of 14 ms for request time and 15 ms for upstream response time. The client, proxy and server share two CPUs. The phases run sequentially against a growing database, so their differences are approximate. No application tuning was applied. The previous failure cannot be attributed conclusively without comparable measurements during concurrent soak.

Run `python3 qualify_tls_staging.py --load-seconds 15 --diagnostics` in the isolated staging directory. Direct HTTP is restricted to loopback and is for diagnostics only. The full A3 route mix, independent generator and peak-cycle acceptance remain outstanding.

## Local evidence

- REL05 has a [manifest signing prototype](../../scripts/release_attestation.py) and [tamper test](../../scripts/test_release_attestation.py). Linux OpenSSL test passed using disposable RSA keys and synthetic archives. Windows skipped the test because OpenSSL was unavailable on PATH. The workflow does not yet enforce this signature. Cargo metadata covers Rust packages, including possibly unused packages. It does not inventory native libraries or prove the builder identity.
- FFI05 has an [offline consumer test](../../scripts/test_ffi_consumer.py). Windows and WSL each built the adapter and ran the consumer in a temporary directory. These are two OS environments on one machine. Independent machines and an external owner are still required by FFI05/07/08.
- AND06 has a screen state prototype in the Android template, with navigation, saved state and changed-field updates. The standalone Java test and offline debug APK build passed. A fresh debug APK was installed on the connected API 36 arm64 device. This does not qualify API 37 permissions or two-device audio.
- GPU07 has a [synthetic inference probe](../../scripts/probe_onnx_inference.py). ONNX Runtime 1.31.0 CPU execution matched NumPy on all 100 runs of a four-element Add graph. One local run measured about 17.18 ms session startup and 0.025 ms median inference. This is a Python runtime feasibility probe. It does not establish LLIR native integration, GPU inference speed or a licensed production model. Record those gaps before deciding whether to retain the adapter.

## Release identity

Signing is deferred. The following procedure is reserved for a future signed candidate. Keep inventory and license checks active.

On the trusted build host run cargo metadata with locked dependencies and save the output outside the source tree. Inventory native libraries and licenses separately. Verify the actual archive contents and bind the native inventory, builder identity and toolchain to the release attestation before production use.

The prototype accepts a directory containing the two release archives and their checksum files. Supply a full commit SHA, the metadata path and separate manifest and signature paths. Use OpenSSL with an operator-managed private key to sign. Verify with the public key obtained through an independent trusted channel. Keep the key outside source control and restrict signing permissions. Rehearse tampering and rotation. The current signature covers the manifest and the archive digests. A trusted builder must establish the source-to-artifact relationship before signing.

```sh
python scripts/test_release_attestation.py
python scripts/release_attestation.py verify --stage STAGED --metadata METADATA.json --commit FULL_SHA --manifest MANIFEST.json --signature MANIFEST.sig --key TRUSTED_PUBLIC.pem
```

## External decisions

| Gates | Next action and evidence |
|---|---|
| SEC07 | Assign a reviewer independent of the implementation. Review threat boundaries, native ownership, capability denial and release inputs. Record findings, fixes and reviewer decision. |
| REL05/07/08 | Signing is deferred. Resume only on an owner decision. Run the exact signed candidate with two independent pilot users for seven days. Publish support and rollback instructions after acceptance. |
| FFI05/07/08 | Transfer pinned sources and lockfile to two clean machines, rebuild offline and compare results. Have an independent consumer maintain and upgrade the adapter. Record ownership. |
| NET06, OPS04–08 | Obtain an isolated authorized TLS endpoint and test alert receiver. Run certificate renewal, trusted forwarding, readiness failure, alert receipt, restore, rollback and peak-cycle pilot. Record RPO/RTO and operator approval. |
| DESK08 | Run the packaged SDL3 app on the intended desktop hardware, test accessibility and recovery, record frame times and dependency versions. |
| AND02/03/05–07 | Install the exact APK on two physical devices including API 37+ as available. Exercise permission denial and revocation, process recreation and two-way audio with interruption. Retain device identities and measured delay. |
| DEV04/08 | Approve the model endpoint, budget and isolated worker. Validate containment, run 180 blinded attempts, then held-out evaluation. Record model, prompt and corpus identities. |
| GPU07, FUT08 | No experiment is selected. Reopen only with documented demand, an owner and a licensed model. Measure output parity, cold start, memory and distribution cost. Record retain or defer with evidence. |

Keep each tracker item in its current state until its full acceptance evidence is available. A local prototype cannot supply a human signature, external pilot or unavailable hardware result.
