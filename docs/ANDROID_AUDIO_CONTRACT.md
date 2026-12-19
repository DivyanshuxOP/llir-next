# Android Bounded Audio Contract (A8)

**Status:** The Android template contains an AAudio adapter with bounded capture and playback queues and explicit C host APIs. The queues are host-tested, including concurrent SPSC stress under ASan+UBSan, and separate input/output smoke probes have run on one API 36 arm64 phone. ABI v2 can carry bounded byte values and opaque native handles, but the current generated LLIR module does not yet expose a reusable typed audio-stream API. Its ownership, lifecycle, permission, and foreground-service contract remains to be designed. Peer discovery, network transport, and codec negotiation are outside this adapter.

## NDK Audio Backend Selection

| Backend | API Floor | License / Footprint | Notes |
|---|---|---|---|
| **AAudio** (Selected) | API 27+ (within `minSdk = 29`) | NDK system library (`libaaudio.so`, Apache-2.0) | Low-latency MMAP/shared C11 API, no external C++ dependency |
| OpenSL ES | API 9–29 | Deprecated in API 30 | Avoided for new `minSdk = 29` targets |
| Oboe | API 16+ | Apache-2.0 (external C++ lib) | Unnecessary wrapper when `minSdk = 29` guarantees AAudio |

## Stream Parameters & Bounded Ownership

- **Sample format:** `PCM_I16` (signed 16-bit little-endian).
- **Sample rates:** `16,000 Hz` or `48,000 Hz`.
- **Channels:** `1` (mono) or `2` (stereo).
- **Frame duration:** `20 ms` (`640` bytes @ 16 kHz mono; `3,840` bytes @ 48 kHz stereo).
- **Queue capacity:** Separate fixed `16`-frame capture and playback rings (`LLIR_ANDROID_AUDIO_QUEUE_CAP`), with zero dynamic allocation per audio frame. Capture overflow counts frames dropped by the input callback. Playback overflow reports rejected host/network frames. Playback underrun counts output-callback requests without a queued frame.
- **Queue concurrency:** Capture is input callback → host/network consumer. Playback is host/network producer → output callback. Each ring is single-producer/single-consumer and uses acquire/release atomic head/tail counters. Never add a second producer or consumer to either ring. Stream lifecycle calls must be serialized on a control thread and must not race each other.
- **Callback sizing:** Capture accumulates device callback chunks into complete 20 ms frames. Playback stages a complete frame and can render it over multiple smaller AAudio callback buffers. The staging frame is included in `llir_android_audio_playback_pending_frames` until fully copied to output buffers.
- **Permission & foreground gate:** Microphone capture requires both `RECORD_AUDIO` granted and `is_foreground == 1`. Permission revocation or backgrounding immediately stops capture and returns a typed error.
- **AAudio lifecycle:** The Android template owns the AAudio streams and closes them during stop/reconfigure/shutdown. Permission revocation and foreground loss stop capture and clear queued microphone frames. Existing stopped streams are restarted on a subsequent start request. Playback permission and background-service policy remain the Android host's responsibility.
- **Playback queue latency metric:** Android builds record average and maximum time from a PCM frame entering the playback queue until the AAudio output callback begins consuming it. This is software queue-to-callback latency, not acoustic one-way latency or network round-trip time.
- **Known scope limit:** The C adapter exposes explicit `capture_read_frame` and `playback_write_frame` endpoints for a host/JNI networking layer. The generated LLIR ABI does not yet expose native handles or audio buffers, so these are not direct `std/android` opcodes and do not implement peer transport.

## Host API ownership

| API | Caller role | Buffer ownership | Queue endpoint |
|---|---|---|---|
| `llir_android_audio_capture_read_frame` | Host/network consumer | Copies one complete PCM frame into caller storage | Capture callback → host |
| `llir_android_audio_playback_write_frame` | Host/network producer | Copies one complete PCM frame from caller storage | Host → playback callback |
| `llir_android_audio_capture_queued_frames` | Observer | Returns a bounded, approximate concurrent snapshot | Capture queue |
| `llir_android_audio_playback_queued_frames` | Observer | Returns a bounded, approximate concurrent snapshot | Playback queue |
| `llir_android_audio_playback_pending_frames` | Observer | Includes frames in the output callback's partial-frame staging buffer | Playback queue and staging buffer |
| `llir_android_audio_playback_callbacks` | Observer | Monotonic count of output callbacks observed since init | Playback callback |
| `llir_android_audio_playback_latency_avg_ns` / `..._max_ns` | Observer | Queue-enqueue to first output-callback consumption timing; Android only | Playback queue |
| `llir_android_audio_stop_capture` / `stop_playback` | Serialized control thread | Closes that stream and clears its queued PCM data | One direction |
| `llir_android_audio_stop` / `shutdown` | Serialized control thread | Stops both streams and clears both queues | Both directions |

One stream object must have one serialized lifecycle owner. Start, stop, reconfigure, and shutdown must not run concurrently. Frame read/write calls may run on the respective queue endpoints while the stream remains active. The C adapter currently receives PCM16 frames only. Codec, packet framing, jitter buffering, encryption, peer discovery, and network backpressure belong to the higher-level transport.

`std/android.llir` provides matching pure helpers for the supported PCM format, frame duration, queue capacity, maximum frame size, and status codes. They let LLIR application logic validate transport framing against the native adapter constants. Native stream handles and frame buffers still cross through the host/JNI C API because the current LLIR-facing audio module does not yet expose a typed stream-handle API.

Playback queue depth and queue-to-callback average/maximum are diagnostic software metrics. They do not measure acoustic one-way latency or network round-trip time. A user-facing LLIR audio API should expose these only after its handle ownership, thread-safety, permission, foreground-service, and shutdown semantics are finalized.
