# LLIR public performance research notes

December 3, 2026. Scope covers native builds, HTTP request handling, SQLite reuse, and the interpretation of published LLIR benchmarks.

## Primary sources

- **LLIR matched HTTP benchmark.** The report compares throughput, sampled peak RSS, and latency for specific HTTP fixtures on Ubuntu under WSL, with separate keep-alive and fresh-connection runs. The Rust fixture uses a custom server. Large stalls across implementations left the comparative tail-latency results inconclusive. [LLIR matched HTTP benchmark](v1.0-matched-http-benchmark-2026-12-02.md)
- **HTTP/1.1 connection management.** RFC 9112 defines persistence and requires servers to send pipelined responses in request order. [RFC 9112 §9.3](https://www.rfc-editor.org/rfc/rfc9112.html#section-9.3)
- **Event-loop architecture.** NGINX workers process I/O and timers in an event loop and can offload blocking work to a thread pool. This is architectural precedent for separating connection handling from blocking work. [NGINX development guide](https://nginx.org/en/docs/dev/development_guide.html#event_loop)
- **SQLite statement reuse.** SQLite documents binding parameters and resetting a prepared statement to avoid recompiling the same SQL. The benefit depends on the statement and how much time it spends executing and returning results. [SQLite C interface §6](https://sqlite.org/cintro.html#binding_parameters_and_reusing_prepared_statements)
- **Tail-latency measurement.** Lancet studies open-loop load and shows how client infrastructure and workload configuration can affect tail estimates. Use scheduled arrivals and comparable offered rates when evaluating latency under load. [Lancet, USENIX ATC 2019](https://www.usenix.org/conference/atc19/presentation/kogias-lancet)

## Claim limits

- LLIR emits C and uses a downstream compiler to produce native binaries. Report standalone C emission, cold native builds, warm native builds, and binary size separately. Attach timing and size figures to the named fixture, platform, compiler settings, and cache state.
- The inline path applies to eligible plain-HTTP handlers. SQLite connection reuse is opt-in for eligible HTTP worker reads against a configured absolute database path. The statement cache defaults on within that reuse path. Request arenas support reclamation of request-scoped allocations. A general memory-safety guarantee or a claim of zero cross-request heap growth would require separate evidence.
- Present throughput, CPU, and memory numbers with the named server fixtures and workload. The existing comparisons leave a general advantage over Go or Rust unestablished. Keep private staging paths, short shared-host samples, standalone Python SQLite ratios, and results from local stress fixtures out of public headline claims. Architecture papers and optimization manuals can provide background for experiments. Evidence for LLIR performance comes from measurements of LLIR itself.
