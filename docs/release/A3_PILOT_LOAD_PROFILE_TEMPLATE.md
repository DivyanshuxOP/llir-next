# A3 Pilot Load Profile & Service Budgets (Approved 2026-12-19)

> **Status**: `Review` (approved by owner on 2026-12-19; independent reviewer assignment remains open before public **W5** pilot).

## Ownership

| Role | Name | Contact / Escalation |
|---|---|---|
| Service owner | Divyanshu | *Internal* |
| Primary responder | Divyanshu | *Internal* |
| Rollback owner | Divyanshu | *Internal* |
| Independent reviewer | *TBD before public pilot* | *TBD* |

## Pilot Host & Environment (Measured 2026-12-19)

| Field | Value |
|---|---|
| Host / region | `dzai` (`130.210.30.113`, single-node Linux `x86_64`) |
| vCPU / RAM / disk | `2` vCPU / `956 MiB` RAM (`596 MiB` available) / `10 GiB` swap (`105 MiB` used) / `156 GiB` free disk |
| OS & kernel | `Ubuntu 22.04.5 LTS` (`Linux 6.8.0-1068-oracle x86_64`) |
| Reverse proxy / TLS | `/usr/sbin/nginx` + `/snap/bin/certbot` (existing site: `hearth`; **untouched**) |
| Live soak (in progress) | `/home/ubuntu/llir_soak/` (`127.0.0.1:18945`, `PID 2198700`, `2,428 KiB` RSS / `7` FDs after `05:02`, `+0` growth) |
| Test accounts & staging URL | **Loopback only** (`127.0.0.1:18945`, SSH tunnel — no public DNS/Nginx change) |

## Target Workload & Proposed Ceilings

| Budget | Proposed ceiling (for sign-off) | Measured reference (2026-12-19) |
|---|---|---|
| Expected steady-state rate | `100` req/s | `300` req/s open-loop (WSL, 0 err/drop) |
| 1.5× burst sustain (30 min) | `150` req/s | *Pending 30-min run on `dzai`* |
| Route mix | JSON / form / SQLite / static / `/healthz` | Fixed fast route (soak) |
| Concurrency | `16` parallel clients (`LLIR_SERVE_WORKERS=2`) | `2` concurrent fresh-conn (soak) |
| SQLite database size | `<= 256` MiB (single writable node) | N/A |
| `p50` / `p95` / `p99` deadline | `<= 5` / `<= 20` / `<= 50` ms | `0.746` / `1.186` / `1.738` ms (WSL `--fast`) |
| Peak RSS ceiling | `<= 32` MiB (headroom vs `596 MiB` avail) | `2.37 MiB` (live soak on `dzai`) |
| Post-drain retained RSS | Within `5%` of first stable hour (24h soak) | `+0 KiB` at `05:02` (soak running) |
| CPU per request | `<= 0.5` ms | `0.0644` ms (WSL) |
| Error / drop rate | `0` wrong responses; `< 0.1%` overload 503 | `0` |
| RPO (max data loss) | `<= 15` min (periodic online backup) | Backup/restore verified locally (`W3`/`W4`) |
| RTO (max restore time) | `<= 10` min | *Pending fresh-host restore drill* |
