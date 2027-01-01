# A3 counter candidate qualification

The counter change originates in commit `155bc63bfa8d06aa1d0446b8ca2d78afb7f81077` (`examples/issue_tracker/main.llir`). The qualification source SHA-256 `849f0792ce884cd3cf6e29748972010992b33c6a0248ba472900d451df0d829c` matches the commit's Git blob with LF converted to CRLF. The candidate reads the primary-keyed `issue_meta` total for metrics and maintains it with insert/delete triggers. The source also includes the static route. The CSS asset was untracked in the workspace and its digest is recorded separately.

## Results

| TLS phase | Completed / offered | Errors / drops | p50 / p95 / p99 | LLIR CPU/request | Sampled peak RSS |
|---|---:|---:|---|---:|---:|
| 100/s, 5 min | 30,000 / 30,000 | 0 / 0 | 1.08 / 4.91 / 14.01 ms | 0.331 ms | 4.48 MiB |
| 150/s, 30 min | 270,000 / 270,000 | 0 / 0 | 1.05 / 4.50 / 12.84 ms | 0.320 ms | 4.47 MiB |

The prior full qualification recorded 0.463 and 0.698 ms CPU/request respectively, with 52 peak drops. Both candidate phases met the workload limits in this run. The comparison includes different source and build digests and does not isolate individual causes.

The outage produced a proxied 502. Backup integrity passed, 70,600 rows were restored, and the candidate restarted in 0.569 seconds. The distinct rollback executable was the prior fast aggregate build, and switched in 0.017 seconds. Recovery used the same host and original database for rollback. The full run used the earlier harness, which compared ordered SQLite issue rows on restore and checked rollback metrics through TLS.

## Follow-up smoke

The subsequent uncommitted transactional startup fix used the enhanced verifier, including SQLite counter comparison and restored metrics over TLS. With 70,000 seeded issues, the two 20-second phases completed 5,000 requests without errors or drops and restored 71,000 rows. This smoke run does not establish full-duration qualification for the changed source. See migration smoke and [migration input digests](migration-inputs.sha256).

The [machine grade](counter-grade.json) reports workload pass and stage evidence failure because external webhook delivery remains unverified. Local alert verification passed. Production acceptance remains open. Sampled RSS can miss short peaks. Post-drain retention, DB size, host identity, owner sign-off and fresh-host recovery require separate evidence.

Evidence includes the full qualification, smoke run and [input digests](counter-inputs.sha256).

Raw qualification logs are retained in the private evidence store and are excluded from the public snapshot.
