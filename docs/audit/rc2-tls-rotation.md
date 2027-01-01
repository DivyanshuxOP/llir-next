# RC2 NET06 local TLS rotation rehearsal

The [rehearsal](../../scripts/test_tls_rotation.py) passed on Ubuntu 24.04 under WSL using private Nginx 1.24.0 and local OpenSSL. The proxy listened only on loopback on an ephemeral port. Two temporary certificate authorities signed distinct server certificates for the same test hostname. The client used normal certificate-chain and hostname verification.

| Check | Result |
| --- | --- |
| Initial certificate and hostname | Pass |
| Reload serves new certificate with new CA | Pass |
| Old CA rejects new certificate | Pass, verification code 20 |
| Wrong hostname before and after reload | Pass, verification code 62 |
| Distinct certificate fingerprints | Pass |

The script terminated its own Nginx process and removed the temporary directory containing the test keys and configuration. No system Nginx configuration or trust store was changed.

Run on Linux with `python3 scripts/test_tls_rotation.py --nginx /path/to/private/nginx`. OpenSSL and a Nginx build with HTTP SSL support are required.

This rehearses local certificate replacement and reload. Authorized production routing, certificate issuance and renewal, external client trust, and operator approval remain open.
