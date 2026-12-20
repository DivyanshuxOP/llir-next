# Oracle loopback churn — interim evidence

At 07:38 UTC on December 20 the server and load generator had run for approximately 18 hours and 2 minutes. The live server showed 2,428 KiB RSS. The [saved report prefix](oracle-churn-2026-12-20-partial.txt) covers 33,913.8 seconds with 113 interval reports and 35,977,750 completed requests. Every recorded interval showed 2.37 MiB and seven descriptors. Later samples and the final result were unavailable at capture. The harness used buffered output. Do not infer values between the saved prefix and the live reading.

| File in the isolated run directory | SHA-256 measured during run |
|---|---|
| soak_srv | `77e23d03599f894b02ef1bf99cee2b4a99a101507a30b2bbb8a5a53a4a56974a` |
| soak_srv.c | `1a06cfabc9bc4e665ffbae0b760bb4c4ccdd929947c2bfa802a3b0d5f83eef68` |
| stress_http_churn.py | `bd36e510d678df55ad269023534db92cb96eef549799d5ad7b101db306fba961` |

The run uses two concurrent fresh connections, 50 warmup requests, a 10-second resource sampler, 300-second reporting and an 86,400-second target. It checks HTTP 200 on GET / only. The local harness gained explicit flushing after this run started.

Run `python scripts/check_churn_soak.py docs/performance/oracle-churn-2026-12-20-partial.txt` to reproduce the incomplete result (exit 2). Capture the full log separately when available. Check the first and last hour under load, final growth limits, peak RSS and report gaps. This does not measure post-drain retention, allocator internals, response body correctness, TLS or A3 mixed-route throughput. Keep MEM07 and W5 open for their separate evidence.
