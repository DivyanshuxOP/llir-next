# LLIR service rollout guide

Use this checklist when replacing a running native service with a binary built by LLIR. Keep service behavior, compiler changes, and host configuration as separately verifiable changes.

## Before the change

1. Identify the exact source revision and compiler binary used for the candidate.
2. Run the service's mock or loopback end-to-end tests against that candidate.
3. Verify required capabilities, environment-variable names, data paths, and listening ports without printing secret values.
4. Build Linux artifacts against the oldest supported glibc on the deployment fleet, or use a static musl compiler where compatible. Run the compiler and a compiled probe on the target host before using the binary for service builds.
5. Record the current PM2 status, restart count, uptime, RSS, swap, and local health response.
6. Copy the current executable to a timestamped rollback location. Preserve mutable application data and PM2 definitions.

## Cut over one service

1. Copy the candidate to a temporary file in the same release directory as the active binary.
2. Set executable permissions and compare the staged file hash with the candidate.
3. Atomically rename the staged file over the active executable.
4. Restart only the service being changed.
5. Confirm PM2 reports `online`, the process executable resolves to the expected release path, and local health checks pass.
6. Check RSS, swap, thread count, and required connections after startup and after a short idle interval.
7. Keep the rollback binary until the service has passed its normal traffic check. Restore it atomically if startup, health, or correctness checks fail.

Do not use a high cumulative PM2 restart count alone as evidence of a current crash loop. Check process uptime and the change in restart count during observation.

## Evidence and limits

- Keep access tokens and environment-file contents out of terminal output, benchmark artifacts, and repository documentation.
- Prefer local health checks and isolated mocks. A live model/API request can incur cost and may expose user data, so make it only when explicitly included in the rollout scope.
- Report the number and time window of sampled errors. A single upstream 503/525 indicates an observed failure, but does not identify the cause without correlated request diagnostics.
- Do not describe an idle-window RSS measurement as a long-term memory guarantee. Confirm a plateau under representative traffic before making that claim.
- Keep host-specific paths, service names, and rollback artifacts in private operator notes. This guide is intentionally generic.

## LLIR verification

For a runtime C change, run formatting and lint checks, the focused runtime test suites, C11 `-Wall -Wextra -Werror`, and ASan/UBSan on each target where supported. Run the full workspace suite before calling a compiler release verified. Compare the exact candidate with a baseline using repeatable, alternating benchmark runs. See the [performance maturity roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md) and [runtime efficiency plan](RUNTIME_EFFICIENCY_PLAN.md).
