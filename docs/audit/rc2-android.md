# RC2 Android local verification

The Gradle generator resolves the configured compiler to a canonical executable path and declares the executable as a file input. This makes changes to the binary invalidate generation even when the command name is unchanged. The explicit `llircBin` property takes precedence over `LLIRC_BIN` and PATH.

## Evidence

On Windows, using the explicit `target/rc-stabilization/win/target/release/llirc.exe` compiler, `gradlew.bat --offline --no-daemon :app:assembleDebug -PllircBin=<absolute compiler path>` succeeded. The generator executed. A second offline `:app:generateLlirModule` invocation reported UP-TO-DATE. The standalone Java ScreenStateTest passed using javac and java.

SHA256 values from this run

- Compiler `954353673aee205b7dfe5ac07a21e9cd86ca14869428200d96ce79a3d6bfdfc4`
- Debug APK `78a5e09d79e6d5b4872f37b6bc4d32dd4a86a7b7123b83616d0cef53abae00e0`
- Generated C `646e5f04166bfe4757c6e3971ed7cff1c4ca295ce2aa869587c3cef02c9855d3`
- Generated header `e22eb0722f59db38cafbede3ae5425563167503e0495c72058a079219bb007f3e`

APK path `templates/android/app/build/outputs/apk/debug/app-debug.apk`, application ID `dev.llir.template`.

## Limits

This run used existing offline Gradle and SDK caches. Several tasks were up to date. Compiler replacement at the same path was not exercised separately. No device actions were performed for this verification. Interactive permissions, hardware probes, lifecycle and native behavior require separate device qualification.
