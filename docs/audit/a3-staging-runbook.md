# A3 isolated staging qualification

The approved budgets and ownership are in [the A3 profile](../release/A3_PILOT_LOAD_PROFILE_TEMPLATE.md). This drill uses synthetic data and disposable loopback services. It does not authorize a public pilot or production rollout.

## Prepare

Build the candidate with the repository's documented Linux toolchain and run its service-specific tests. Record source, compiler and binary hashes, host and CPU quota, worker count, versions, and the route manifest. Use a new private staging directory with sufficient disk space and no production database or secrets. Run the compiled candidate there as `issue_tracker`. Install nginx and openssl through the host's approved package process. Keep the system nginx configuration and other services untouched.

On Oracle use the approved pilot host and a private SSH session. Bind all staging listeners to loopback. Check available RAM, disk, CPU and existing service health first. Do not change DNS, system nginx, firewall or existing PM2 processes. Use the approved alert destination and secret management mechanism without printing credentials. Confirm both alert endpoints and responder receipt through the approved channel.

## Run

Use the isolated staging harness and its full route manifest. Enable diagnostics for process measurements. Run both 100/s steady traffic and 150/s peak traffic for at least 1,800 seconds at peak. Use 16 bounded clients and two LLIR workers. Capture stdout and stderr privately, excluding secrets and private payloads. The original TLS harness supports loopback only and creates a temporary certificate trusted only by its client. Confirm static content and all application routes are validated by the mixed harness.

Grade the captured stdout with `python scripts/check_a3_stage.py <log> --routes <routes.json>`. The route file is a JSON array of required paths. A nonzero exit means evidence is missing or failed. Review each phase independently. Require p50/p95/p99 at most 5/20/50 ms, zero invalid responses and drops, peak server RSS at most 32 MiB, and server CPU at most 0.5 ms per completed request. Inspect scheduler lag and generator CPU for bottlenecks. Sampled RSS can miss short peaks.

## Recovery and sign-off

Take an online SQLite backup and verify integrity and ordered application rows after draining writes. Record backup age and restore elapsed time against 15-minute RPO and 10-minute RTO. Stop only the disposable candidate, verify the proxy failure and actual alert delivery, restore to a separate database and verify health. Roll back to the preserved candidate and database, verify identity, health and data, and record elapsed time. Endpoint acceptance alone cannot establish human receipt.

Record database size against 256 MiB, post-drain retained RSS against the 5% stable baseline, and host identity separately. The retention budget refers to a 24-hour soak and requires corresponding measurements. Record fresh-host recovery evidence and obtain owner and independent reviewer sign-off before any public pilot. A passing local grade does not establish production acceptance. Stop only processes started by the drill and retain sanitized evidence according to the team's retention practice.

## Run the staged candidate

Place the candidate at `issue_tracker`, a distinct verified fallback executable at `issue_tracker_rollback` and the fixture at `public/style.css` in the private run directory. Copy `qualify_tls_staging.py`, `staging_mixed_load.py` and `a3_stage_alert.py` into the same directory. Save candidate and rollback digests before launch.

```sh
LLIR_SERVE_WORKERS=2 timeout 2250 python3 -u qualify_tls_staging.py \
  --steady-seconds 300 --peak-seconds 1800 --direct-seconds 12 \
  --diagnostics --seed-issues 10000 --rollback-binary issue_tracker_rollback \
  --reuse-worker-reads --upstream-keepalive > qualification.txt 2>&1
```

These two tuning flags apply only inside the disposable drill. The read setting follows the active database through restore and rollback. The proxy keep-alive cache has 16 idle slots and stays local to the private Nginx process. Retain the untuned comparison. For cancellation use the exact command's timeout process and verify that the drill's listeners and children exit.

For a real channel, provision the dedicated test webhook outside the repository and provide `A3_STAGE_WEBHOOK_FILE` or `A3_STAGE_WEBHOOK_URL` privately. Select `--alert-format discord` or `--alert-format generic`. For alerts only, omit both load durations and keep the restore and rollback inputs. The drill emits firing after an observed proxy 502 and resolved after restoring service and validating the rollback. Record event IDs and destination receipt separately. A timeout may leave delivery ambiguous, so reconcile that ID at the destination before resending.

The evidence checker grades the two TLS workload phases separately from direct diagnostics and leaves production acceptance open. Alert delivery uses HTTPS and the approved receiver. Local receiver and HTTPS transport checks are development evidence.
