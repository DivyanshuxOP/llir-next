# M5 native application distribution

Run [package_app.py](../scripts/package_app.py) with Python 3.9+ on the target OS. Use
`python3` on Linux if needed. Build the native executable first. Package a Windows
PE on Windows and a Linux ELF on Linux. The script records the packaging host OS
and checks it on installation. The publisher must check architecture and ABI
compatibility and smoke-test the installed app on each supported system.

## Create a release

For a Windows desktop build, supply a trusted SDL3 runtime matching the executable.

```powershell
python scripts/package_app.py build --kind desktop --binary dist/dashboard.exe --sdl C:/SDL/bin/SDL3.dll --output dist/dashboard-win.zip --sign-key C:/keys/release.pem
python scripts/package_app.py verify dist/dashboard-win.zip --public-key C:/keys/release.pub
python scripts/package_app.py install dist/dashboard-win.zip --prefix dist/dashboard-v1 --public-key C:/keys/release.pub
./dist/dashboard-v1/dashboard.exe
python scripts/package_app.py uninstall --prefix dist/dashboard-v1
```

The Windows loader searches the executable directory for SDL3.dll. Clear any
development override in `LLIR_SDL3_PATH` before launch. Linux desktop packages
include a launcher that sets this variable to the absolute bundled library path.

```sh
python3 scripts/package_app.py build --kind desktop --binary dist/dashboard --sdl /opt/SDL/lib/libSDL3.so.0 --output dist/dashboard-linux.zip --sign-key ~/keys/release.pem
python3 scripts/package_app.py install dist/dashboard-linux.zip --prefix "$HOME/apps/dashboard-v1" --public-key ~/keys/release.pub
"$HOME/apps/dashboard-v1/run.sh"
python3 scripts/package_app.py uninstall --prefix "$HOME/apps/dashboard-v1"
```

Web builds omit SDL. This example uses an unsigned local development archive.

```sh
python3 scripts/package_app.py build --kind web --binary dist/api --output dist/api.zip
python3 scripts/package_app.py verify dist/api.zip
python3 scripts/package_app.py install dist/api.zip --prefix dist/api-v1
./dist/api-v1/api
python3 scripts/package_app.py uninstall --prefix dist/api-v1
```

Use the Windows executable name including `.exe` for a Windows web build.
Use simple ASCII executable names without spaces. Each input must be nonempty
and at most 128 MiB. Only the executable, optional SDL runtime and Linux launcher,
manifest and optional signature enter the ZIP. Ship required third-party notices
alongside the archive. Record the source, version and checksum of SDL in release
records. Provision system dependencies such as SQLite, OpenSSL, graphics drivers
and certificates separately as needed. Keep databases, credentials and other
mutable state outside the versioned installation directory. Launchers preserve
the caller's working directory.

## Signing and trust

Signing and signature verification require OpenSSL on PATH or Git for Windows'
bundled OpenSSL under Program Files. For a local test, generate a disposable
RSA keypair in a private directory outside the checkout.

```sh
openssl genrsa -out release.pem 3072
openssl rsa -in release.pem -pubout -out release.pub
```

Protect the private key. Distribute the trusted public key and installer through
an authenticated channel independent of the ZIP. For releases **always pass
`--public-key` to both verify and install**. This rejects unsigned archives and
prevents signature stripping. Signed archives also fail without a key. Unsigned
checksums detect accidental damage only. The OpenSSL SHA-256 signature covers
the exact manifest bytes, including the application layout and SHA-256 digest
of every payload. ZIP metadata is ignored during installation. This provides
package authentication only. For Authenticode, sign the executable before
packaging and verify its Windows publisher separately.

## Updates and removal

Use a fresh ZIP path and a new prefix in a trusted parent directory. Installation
verifies the payload before staging it and renaming the directory into place.
Smoke-test the new version, switch the service or shortcut, then stop and
uninstall the old version. Keep the previous release for rollback until the new
version passes checks. Version selection and downgrade prevention are operator
responsibilities. Run uninstall only against your own trusted installation.
It checks all managed file hashes before removal and preserves unrelated files.
If a managed file changed, inspect and back it up before restoring the original
and retrying. No elevated privileges or system registration are required.

Run `python scripts/test_package_app.py -v` on each OS. The signature case
skips if OpenSSL is unavailable.
