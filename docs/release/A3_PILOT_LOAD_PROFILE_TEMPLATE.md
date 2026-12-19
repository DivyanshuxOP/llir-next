# A3 Pilot Load Profile & Service Budgets (Draft Template)

> **Status**: `Blocked` (operator assignment and target host reservation pending). Unset limits block **W5** web qualification.

## Ownership

| Role | Name | Contact / Escalation |
|---|---|---|
| Service owner | *TBD* | *TBD* |
| Primary responder | *TBD* | *TBD* |
| Rollback owner | *TBD* | *TBD* |
| Independent reviewer | *TBD* | *TBD* |

## Pilot Host & Environment

| Field | Value |
|---|---|
| Host / region | *TBD (single-node Linux x86_64)* |
| vCPU / RAM / disk | *TBD* |
| OS & kernel | *TBD* |
| Reverse proxy / TLS | *TBD (Nginx / Caddy with automated cert renewal)* |
| Test accounts & staging URL | *TBD (isolated from production)* |

## Target Workload & Ceilings

| Budget | Proposed baseline (confirm at kickoff) | Measured on WSL reference (2026-12-19, 1 vCPU) |
|---|---|---|
| Expected steady-state rate | *TBD* req/s | 300 req/s (4,500 reqs, 0 err/drop) |
| 1.5× burst sustain (30 min) | *TBD* req/s | *Not yet run* |
| Route mix | *TBD* (JSON / form / SQLite / static / SSE) | Fixed fast route |
| Concurrency | *TBD* | Open-loop |
| SQLite database size | *TBD* MiB | N/A |
| `p50` / `p95` / `p99` deadline | *TBD* ms | `0.746` / `1.186` / `1.738` ms (`--fast`, 2 workers) |
| Peak RSS ceiling | *TBD* MiB | `2,048 KiB` (`2.0 MiB`) |
| Post-drain retained RSS | Within 5% of first stable hour (24h soak) | *Not yet run* |
| CPU per request | *TBD* ms | `0.0644 ms` |
| Error / drop rate | `0` wrong responses; `< 0.1%` overload 503 | `0` |
| RPO (max data loss) | *TBD* | *Not yet run* |
| RTO (max restore time) | *TBD* | *Not yet run* |
