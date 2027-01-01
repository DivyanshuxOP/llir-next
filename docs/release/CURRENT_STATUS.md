# LLIR release and deployment status

| Area | Status | Evidence |
| --- | --- | --- |
| Core compiler | v1.0.1-rc.1 is a published unsigned prerelease for Windows and Linux x86-64. Both archives include matching SHA-256 files and the release provides an SBOM. v1.0.0 is the prior stable release. | [Prerelease and assets](https://github.com/DivyanshuxOP/llir-next/releases/tag/v1.0.1-rc.1) · [Tagged release CI](https://github.com/DivyanshuxOP/llir-next/actions/runs/53136694781) |
| Website | The documentation site is live on GitHub Pages. | [LLIR website](https://divyanshuxop.github.io/llir-next/) · [Pages run](https://github.com/DivyanshuxOP/llir-next/actions/runs/53139047418) |
| Development branch | The missing issue tracker schema initializer that broke the Windows and Ubuntu runs was fixed in `98b0b58`. Use the linked run for the status of that fix. | [Master CI after the fix](https://github.com/DivyanshuxOP/llir-next/actions/runs/53140226545) |
| Web framework | The prerelease compiler passed an isolated Oracle smoke run with 8,250 requests, zero drops and errors, local alerting, and restore and rollback on the same host. External HTTPS, recovery on a separate host, and operator approval remain open. | [Web readiness matrix](../RELEASE_READINESS_MATRIX.md) |

The owner waived signing, the independent security review, friends' reports, and the seven-day pilot for this prerelease. The waivers are recorded decisions. Seven consecutive nightly sanitizer runs remain unverified. Desktop, Android, GPU and external FFI adapters remain experimental. Ownership analysis is advisory and opt-in.

See the [release tracker](../LLIR_EXECUTION_BACKLOG.csv) and [ecosystem action queue](../strategy/GATES.csv) for the remaining work.
