# Android Local Networking & Discovery Contract (A7)

**Status:** UDP/protocol contract and Java/JNI `NsdManager` resolution callback path are implemented in the experimental Android template. API 37 permission behavior and multi-device Wi-Fi discovery/audio remain open. The standalone C NSD validation helper does not perform discovery by itself.

## Protocol Bounds & Replay Rules

- **Peer identity (`peer_id`):** `1..=64` UTF-8 bytes, excluding `|`, `\r`, `\n`.
- **Room/channel filter (`room`):** `1..=64` UTF-8 bytes, excluding `|`, `\r`, `\n`.
- **Datagram limit:** `1,400` bytes maximum (`LLIR_ANDROID_UDP_MAX_BYTES`) to avoid IP fragmentation on standard 1,500-byte Wi-Fi MTUs.
- **Timeout:** `1..=30,000` ms per receive/poll operation; zero-blocking or unbounded waits are rejected.
- **Replay protection:** Frames carry a monotonic non-negative `seq` integer per peer; `android_net_should_accept_frame` rejects frames whose `room` does not match `expected_room` or whose `seq <= last_seq`.

## API 36 vs. API 37+ Permission Path

- **API <= 36:** Requires app manifest `INTERNET`, `ACCESS_NETWORK_STATE`, and `CHANGE_WIFI_MULTICAST_STATE` (for mDNS/NSD), plus active local interface readiness.
- **API 37+:** Broad local UDP or mDNS/NSD access requires runtime `android.permission.ACCESS_LOCAL_NETWORK` grant before opening sockets or starting NSD discovery (per Android's local-network permission guidance).
- **Fail-closed guarantee:** When permission is denied or revoked (`has_local_net_perm == 0`), every UDP and NSD entry point returns `LLIR_ANDROID_NET_ERR_PERMISSION_DENIED` (`-10`) immediately, performs zero socket/NSD syscalls, and never falls back to WAN routing.
