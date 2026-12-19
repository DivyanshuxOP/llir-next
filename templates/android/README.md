# LLIR Android Template (A5)

Reproducible Gradle + CMake template that compiles `app/src/main/llir/module.llir` via `llirc -c --library --target=android` into `libllir_module.so` and links it from a separate JNI translation unit (`libllir_jni.so`).

## Pinned Versions
- Gradle: `8.14.3`
- Android Gradle Plugin: `8.12.2`
- Compile/Target SDK: `36` (`minSdk = 29`)
- NDK: `29.0.13846066`
- CMake: `3.22.1`
- ABIs: `arm64-v8a`, `x86_64`

## Build Debug APK
```powershell
.\gradlew.bat :app:assembleDebug -PllircBin="D:\Projects\APP DEV\llir\target\release\llirc.exe"
```

## Release Signing
Release signing is never embedded. Set `LLIR_RELEASE_KEYSTORE`, `LLIR_RELEASE_KEYSTORE_PASSWORD`, `LLIR_RELEASE_KEY_ALIAS`, and `LLIR_RELEASE_KEY_PASSWORD` in the environment before running `:app:assembleRelease`.

## Interactive device smoke test

On first launch, the template requests microphone access and, on Android 13+, notification access. The AAudio capture and notification probes run after the permission result is returned. If microphone permission is denied, capture is skipped and reported as `AAudioCapFrames=-99`. Denying notification permission should leave the other probes available.

To test the actual permission dialogs, install a fresh debug APK and launch `dev.llir.template`. Grant or deny each request and confirm the on-screen summary reflects the choice. Then repeat from **Settings → Apps → LLIR Template → Permissions** to verify the denied-permission path. ADB permission grants alone do not test the interactive dialog flow.
