# 1. LLIR engineering handbook

**Start here.** LLIR already builds native applications. The first decision is whether a specific compiler package can be installed, trusted and recovered on Windows and Linux. Service deployment, desktop, Android and integrations have their own acceptance tests. A compiler release does not approve an application deployment.

This is a working guide for maintainers, reviewers and operators. It adds no implementation or support guarantee. Instructions marked **proposed** are recommendations for the next candidate. The existing [production plan](../LLIR_PRODUCTION_GAMEPLAN.md), [ecosystem roadmap](../LLIR_ECOSYSTEM_ROADMAP.md) and their CSV files own scope and acceptance criteria. If they disagree, record the conflict and obtain a decision from the responsible maintainer before granting approval.

## Use the seven guides together

| When you need to… | Read | Produce |
|---|---|---|
| Decide what to do first | This research review | Ranked risks, missing evidence and a named decision |
| Change a subsystem | [2. System architecture](02-system-architecture.md) | Dependency and lifetime map for the changed path |
| Design and review a patch | [3. Engineering principles](03-engineering-principles.md) | Behavioral contract, failure policy and rollback |
| Organize delivery | [4. Implementation roadmap](04-implementation-roadmap.md) | A small assigned change tied to both trackers |
| Prove behavior | [5. Testing handbook](05-testing-handbook.md) | Reproducer, expected result and test record |
| Evaluate an optimization or service | [6. Performance and reliability](06-performance-and-reliability.md) | Comparable samples and a workload-specific verdict |
| Ship, operate or reverse a change | [7. Release and operations](07-release-and-operations.md) | Signed decision, tested bytes, recovery log and ownership |

For an urgent defect, start with the failing behavior in guide 5. For an ongoing incident, go straight to guide 7. For planned work, follow the table in order. Follow the same ticket through the guides instead of maintaining seven independent checklists.

## Method and limits

This review examined local HEAD `5e54c05` and working-tree follow-ups, including uncommitted installer, CI and churn changes. It compared implementation paths, tests, measurement code and tracker claims with the primary sources below. It did not execute release rehearsals, load tests, an independent audit or live service actions. Record a fresh source digest before relying on any result for a later candidate.

The [ecosystem tracker](../LLIR_ECOSYSTEM_BACKLOG.csv) contains 119 Review, 40 Proposed and one Excluded row. The [production tracker](../LLIR_EXECUTION_BACKLOG.csv) contains 29 Review and three Planned rows. The two plans overlap. Neither distribution yields a percentage of production readiness. In particular, LANG08 records a scope decision on generics. It is not an implementation result.

Use four evidence levels in review notes. **Observed** means a source path or raw record was inspected. **Reported** means a prior summary asserts a result. **Reproduced** means the reviewer ran it on a named build. **Accepted** requires the appropriate decision owner and the full gate. Do not silently upgrade a report to a reproduction.

## Findings that change the order of work

| Priority | Evidence and interpretation | Next decision and proof |
|---|---|---|
| Immediate | [Runtime integer summation](../../crates/llirc/src/rt/rt_fs.c) checks decimal accumulation against an unsigned maximum, then converts to a signed value and adds it to a signed total at two endpoints. That guard alone cannot establish signed range safety. | Freeze signed semantics, test both endpoints and require sanitizer-clean boundary results before using the workload as a correctness or speed reference. See guide 3. |
| Immediate | [Streaming harness](../../scripts/benchmark_stream_sum_64m.py) inserts a literal zero into LLIR output and its report. The materializing branch calculates array capacity. Those values have different measurement methods. | Preserve the [historical run](../performance/p4-stream-sum-64m-2026-12-19.json). Reclassify heap savings as unverified pending comparable instrumentation. Whole-process peak is a separate observation. |
| Immediate | [D2 runner](../../scripts/run_d2_eval.py) has behavioral prompts and a filtered child environment. Its direct subprocess calls do not establish the offline worker, resource ceilings or process-tree cleanup required by the [isolation policy](../security/SEC05_EVALUATOR_ISOLATION_AND_RESPONSE_2026-12-20.md). | Demonstrate those controls outside the runner, separate the credentialed requester from execution, then qualify hidden tests before buying model calls. |
| Immediate | REL04, MEM07 and OPS01 each have 17 CSV fields under a 16-field ecosystem header. A reader may show the date as the decision and silently discard the result. | Preserve the file, inspect the trailing date and narrative separately, decide whether to add a review-date column everywhere or fold the date into Decision. Require round-trip equality for all other rows and a strict width check. |
| Release | [Workflow](../../.github/workflows/ci.yml) stages both archives and uses a draft. Checksums beside the archive detect mismatches, but a shared source for both provides no independent identity proof. Draft creation is followed by automatic publication in the current job. | Before a real tag, prove approval and provenance, test a failed platform job on hosted CI and show that no partial release appears. |
| Service | [Interim evidence](../performance/oracle-churn-2026-12-20.md) records a prefix of a fixed-route run. [Churn client](../../scripts/stress_http_churn.py) checks a status prefix. It does not validate durable effects or mixed-route bodies. | Collect the complete log and separately run the approved A3 mix with body validation, independent generator monitoring and a fresh-host restore. |
| Ecosystem | [Architecture decisions](../ECOSYSTEM_ADRS_2026-12-20.md) defer new backends, drivers, registry operation and speculative platforms. | Reopen only with workload evidence, a maintainer, a distribution plan and an affordable reversal. |

## What the research changes in LLIR

| Source | Principle supported | Application and limitation |
|---|---|---|
| [NIST SSDF 1.1](https://csrc.nist.gov/pubs/sp/800/218/final) | Integrate secure development and response throughout delivery. | Assign a boundary owner before implementation and carry incident follow-up into tests. This mapping does not certify compliance. |
| [SLSA provenance](https://slsa.dev/spec/v1.2/provenance) and [Reproducible Builds definition](https://reproducible-builds.org/docs/definition/) | Artifact origin and independent byte-for-byte recreation answer different questions. | Verify the build identity and input digests. Separately compare independent builds for each target before claiming reproducibility. |
| [OWASP ASVS](https://owasp.org/www-project-application-security-verification-standard/) | Web controls should have explicit technical verification requirements. | Select and pin applicable requirement IDs for sessions, validation, access control and error handling. Record untested areas. |
| [SQLite online backup](https://www.sqlite.org/backup.html) and [WAL](https://www.sqlite.org/wal.html) | Snapshot consistency, checkpoint behavior and concurrent access affect recovery. | Exercise online backup while writes occur, then reconcile an independent acknowledgement log on a fresh host. |
| [Grafana load models](https://grafana.com/docs/k6/latest/using-k6/scenarios/concepts/open-vs-closed/) and [Google SRE monitoring](https://sre.google/sre-book/monitoring-distributed-systems/) | Waiting for a response changes arrival rate. Traffic, latency, errors and saturation must be considered together. | Use scheduled arrivals to qualify capacity and fixed concurrency to diagnose client behavior. Observe the generator too. |
| [Google SRE canarying](https://sre.google/workbook/canarying-releases/) | Reduce exposure and compare a candidate against a control before widening deployment. | Protect the single SQLite writer. Rehearse on isolated data, then use a controlled cutover with a previous version available. |

## Decision rule

Correctness, containment, recoverability and data integrity are mandatory for the affected scope. Then compare user benefit, maintenance cost, measurable resource savings and rollback complexity. If two proposals meet the same acceptance criteria, prefer the smaller reversible change. If a platform lacks evidence, record the unsupported combination explicitly. Never average an unresolved critical defect into a favorable score.

### Alternatives worth revisiting

| Decision today | Cost of staying with it | Evidence that would change the decision |
|---|---|---|
| Retain C11 and the existing native toolchain | Native C compilation and linking can dominate small edit cycles. Generated C diagnostics can be difficult to map back to LLIR. | Split frontend, C compile, link and startup times on representative projects. Compare a reversible cache or faster development profile against an isolated alternate backend under the same semantics. Low frontend time alone cannot rule out backend gains. |
| Keep a single writable SQLite service for the first pilot | Lock contention and backup cadence constrain write-heavy applications. | Measure busy time and p99 at fixed write mixes, shorten transactions and repeat. Follow DB08 if two independent consumers still exceed their budgets and an adapter maintainer is available. |
| Extend the existing desktop adapters | Two application paths require separate focus, scaling, lifecycle and packaging checks. | Compare the same editable screen under each path with keyboard and assistive technology tasks, frame measurements, package cost and recovery. A missing accessibility path is a support limitation even when rendering is fast. |
| Keep source-pinned packages with offline verification | Discovery and coordinated updates require more manual effort. | Document repeated onboarding failures and independent publishers. Require a moderation, signing, incident response and restoration plan before choosing to operate a registry. |

For every comparison, record the least expensive reversible option, the strongest competing approach and the result that would overturn the current choice. Preserve a negative result so the next contributor can see why a promising change was deferred.

---

LLIR engineering handbook · **1** · [2](02-system-architecture.md) · [3](03-engineering-principles.md) · [4](04-implementation-roadmap.md) · [5](05-testing-handbook.md) · [6](06-performance-and-reliability.md) · [7](07-release-and-operations.md) · [Documentation index](../README.md)
