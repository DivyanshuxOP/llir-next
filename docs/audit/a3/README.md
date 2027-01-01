# A3 isolated Oracle qualification

See the [latest counter candidate qualification](counter-155bc63.md) for the passing local TLS workload and remaining alert gate.

The run used x86-64 Ubuntu 22.04 on the approved Oracle host, two LLIR workers and a private run directory. LLIR, Nginx and the open-loop generator shared this host. Both listeners bound to loopback. The application used 10,000 seeded synthetic issues at startup, with no production database. Static traffic fetched the LLIR-served CSS asset and verified its contents. The five equal-share routes were issue creation, issue JSON, SQLite-backed health, metrics and static CSS.

Three GPT-6 Luna agents implemented and checked static workload coverage, HTTPS alert delivery and A3 evidence grading. The coordinating run compiled the exact binaries on Oracle, ran the drills, compared the performance options and collected the evidence.

## Decisions and evidence

- The first short Oracle run verified all five routes, a TLS trust check, a simulated readiness failure, recovery and distinct-binary rollback. It restored 10,600 rows. Short-run log
- The first five-minute steady phase at 100 requests/s passed response, drop and latency checks and used 0.690 ms of LLIR CPU per completed request. The 0.50 ms budget was exceeded. That run stopped shortly after beginning the 150/s phase. Baseline
- Local short comparisons supported testing existing SQLite read-connection reuse and private Nginx upstream keep-alive together. These changes target repeated connection setup. The comparison did not identify the individual contribution of each setting. WSL baseline · WSL tuned
- The 30-second Oracle recheck completed 3,000 steady and 4,500 peak requests without drops or invalid responses. LLIR CPU was 0.427 ms/request and 0.456 ms/request respectively. It restored 11,500 records and used a distinct fallback binary. Tuned short-run log
- Webhook notifications use an explicit HTTPS test destination. A controlled HTTPS receiver verified both alert payload formats. An external receiver requires a private endpoint reference and delivery verification.
- The fallback binary uses the default build configuration and the candidate uses the fast configuration. They share the same application source and have distinct recorded digests. This demonstrates switching an executable and restoring the original database on the same host. Fresh-host and prior-production-release recovery are separate qualifications.

See run inputs, [input digests](inputs.sha256), host details and the [reproduction and acceptance runbook](../a3-staging-runbook.md).

## Full five-route workload and rollback

| TLS phase | Duration | Completed / offered | Invalid | Drops | p50 / p95 / p99 | LLIR CPU/request | LLIR peak sampled RSS |
|---|---:|---:|---:|---:|---|---:|---:|
| 100/s | 5 min | 30,000 / 30,000 | 0 | 0 | 1.23 / 4.80 / 12.38 ms | 0.463 ms | 4.87 MiB |
| 150/s | 30 min | 269,948 / 270,000 | 0 | 52 | 1.17 / 4.69 / 17.53 ms | 0.698 ms | 7.16 MiB |

The steady phase met the recorded thresholds. Peak latency and sampled RSS stayed within budget. Peak dropped 0.0193% of scheduled arrivals in the bounded generator and exceeded the 0.50 ms CPU/request limit. The 52 drops are client admissions, so they cannot count as successful responses or server 503s. A partial aggregate sample found 45 proxy/upstream requests of at least 100 ms and a maximum of 432 ms. The aggregate timings leave causality for each drop unresolved.

The outage returned a TLS-proxied 502. The drill took a consistent SQLite backup, verified integrity and exact ordered issue records, restarted the candidate from the restored copy in 0.471 seconds and switched to the distinct fallback build with the original database in 0.077 seconds. The fallback passed health, CSS and issue-count checks. The backup snapshot began 0.047 seconds before the deliberate outage. Snapshot age and restore duration are from this controlled same-host exercise. The 24-hour retained memory criterion and fresh-host recovery remain separate.

External webhook delivery remains pending. The WSL end-to-end test captured firing and resolved receipts through HTTPS at a loopback test receiver. No external alert recipient was configured. The release gate remains open.

Full Oracle log · [Machine grade](grade.json) · Proxy tail sample · Local HTTPS alert trace

## Follow-up diagnostics

At 70,000 seeded issues, the 90-second fast build trace completed 13,481 requests with 19 drops and zero invalid responses. LLIR used 14.39 CPU seconds. The default build completed 13,470 with 30 drops and zero invalid responses, using 15.66 CPU seconds. Both missed the CPU budget. The fast build's client-slot samples showed near-on-time scheduling with older requests still in flight. Fast trace · Default trace

An additional 60-second run with temporary SQLite files on tmpfs completed 8,993 of 9,000 arrivals with zero invalid responses and 9.29 CPU seconds. This limited comparison leaves the CPU and tail-latency causes unresolved. The workload remains unqualified. The private staging processes exited after recovery. External alert receipt still requires a configured destination. Tmpfs trace

Raw qualification logs are retained in the private evidence store and are excluded from the public snapshot.
