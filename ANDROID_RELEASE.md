# Android release APKs

The application identifier is `dev.jhonatan.personalchat`. Release APKs use
Tauri's release build, production frontend and Android CSP, including
`frame-src 'none'`. Debug builds keep their independent debug signing.

## Local signing identity

The approved identity is PKCS12, alias `chatwright-release`, with certificate
SHA-256:

```text
620039eb4eb68ff37d90a17e3526fcd117988b80c613d0d1b1b966d2a4a595f3
```

Reuse this identity for updates. Do not regenerate, replace or rotate it during
routine builds. The certificate is valid from 10 November 2026 to 28 March 2054.

This machine's canonical private directory is
`~/Documents/ChatWright/Private/AndroidSigning/` (directory mode `700`, credential
files mode `600`). It contains the existing `release.jks`, `signing.properties`,
an exported public certificate and a private `README.md` with the identity
inventory, backup procedure, recovery checks and current verification status.
The directory was checked as a local, non-symlinked path outside the repository
and the separate Google Drive mount. Reassess permissions and backup/sharing
settings before moving it or adding synchronisation. POSIX permissions restrict
other users; they do not isolate processes running under the owner's account.

Gradle reads exactly one credentials file, selected by a path-only variable:

```bash
export CHATWRIGHT_ANDROID_SIGNING_PROPERTIES="$HOME/Documents/ChatWright/Private/AndroidSigning/signing.properties"
```

There is **no fallback** to `src-tauri/gen/android/keystore.properties`, Gradle
user properties or a default keystore. The former local credentials and original
keystore remain unchanged as migration safety copies, with no build lookup.
Retire them only after verified independent recovery and explicit owner approval.

For another machine, restore the approved keystore outside the repository and
create an owner-only Java Properties file using a local editor:

```properties
storeFile=/absolute/path/outside/the/repository/release.jks
keyAlias=chatwright-release
password=<existing keystore password>
```

The established PKCS12 uses the same store and key password. `keyPassword` is
optional for an existing store that requires it. Java Properties requires literal
backslashes to be escaped as `\\`; take care with leading whitespace. Never
print this file or put a password in an environment variable or shell argument.
Both the properties path and keystore path must be absolute and resolve outside
the repository, with no group/other permission bits on POSIX filesystems.

Release tasks check the private key, authentication, certificate validity,
non-debug identity and SHA-256 of the certificate's DER encoding. A different
valid certificate fails with an explicit signing-identity mismatch. APK packaging,
AAB packaging/signing and release lifecycle tasks depend on the guard; debug
signing remains independent. Do not exclude the validation task with `-x`.

The configuration cache is disabled in `gradle.properties`; explicit cache
activation also fails before signing secrets are read. Do not enable build scans,
credential diagnostics or verbose signing logs. Signing properties and keystores
are ignored by Git, but must still remain outside the checkout. No CI signing
secrets are configured by this process.

Run the focused integration checks after sourcing the Android toolchain:

```bash
python3 tests/android-signing.py
```

They use disposable external keys and random passwords, exercise actual Gradle
validation and inspect the APK/AAB guard dependencies. They do not read the
permanent credentials or package a release with the test key.

Independent encrypted backups and password-manager retention are **pending**.
The private README is the operational procedure and records completed checks;
local retained originals do not count as independent backups. Do not upload
unencrypted signing material. Google Play App Signing and key rotation require a
separate continuity decision before changing the approved identity or this pin.

## Serial verification and build

Provide `JAVA_HOME`, `ANDROID_HOME`, `NDK_HOME` and the corresponding tools on
`PATH`. This machine's existing local setup is available through
`~/.local/share/chatwright-android-tools/env.sh`; source it in the build shell.
It also exports the canonical signing-properties path above. The repository
pins Rust in `rust-toolchain.toml`. Install its
`aarch64-linux-android` target if needed.

Run verification and packaging serially: both write the shared `dist` directory.

```bash
pnpm verify
pnpm build:desktop
pnpm tauri android build --apk --target aarch64 --split-per-abi -- --locked
```

Do not add `--debug` to a release command. The ARM64 output is normally
`src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`.
An old unsigned APK in that directory is not a successful new release.

For an x86-64 emulator, build a separate release with `--target x86_64` and the
same credentials. Label its runtime evidence separately from ARM64 device testing.
To exercise the exact handoff APK on that emulator, package both architectures:

```bash
pnpm tauri android build --apk --target aarch64 x86_64 --ci -- --locked
```

This produces `src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk`.
It contains ARM64 and x86-64 libraries. The emulator exercises its x86-64 library;
physical ARM64 execution still requires the phone's acceptance test.

Debug builds remain available with `pnpm tauri android build --debug --apk
--target aarch64 --split-per-abi -- --locked`, without release credentials.

## Independent APK checks

Use the installed Android SDK Build Tools and command-line tools. Set `APK` to
the newly built APK and select the installed Build Tools version:

```bash
BUILD_TOOLS="$ANDROID_HOME/build-tools/36.0.0"
"$BUILD_TOOLS/apksigner" verify --verbose --print-certs "$APK"
"$BUILD_TOOLS/zipalign" -c -P 16 -v 4 "$APK"
apkanalyzer manifest print "$APK"
apkanalyzer manifest application-id "$APK"
apkanalyzer manifest version-name "$APK"
apkanalyzer manifest version-code "$APK"
apkanalyzer manifest debuggable "$APK"
apkanalyzer files list "$APK"
sha256sum "$APK"
```

Require the exact approved certificate SHA-256 above, and compare with
`keytool -list -v -keystore /path/to/release.jks` (interactive password). Confirm the package identifier,
version, `debuggable=false`, `usesCleartextTraffic=false`, ARM64 native library,
production frontend and `frame-src 'none'`. Tauri embeds frontend resources in
the native library; a missing `assets/index.html` ZIP entry alone is not evidence
that the frontend is absent. Check the packaged configuration and native library,
then verify an offline cold launch. Review the merged permissions against the
existing manifest; do not add storage or broad device permissions for signing.

## Installation and data preservation

Inspect connected devices with `adb devices -l` and use an explicit serial for
every command. Before installing, inspect the existing package:

```bash
adb -s SERIAL shell getprop ro.product.cpu.abilist
adb -s SERIAL shell getprop ro.build.version.sdk
adb -s SERIAL shell pm path dev.jhonatan.personalchat
adb -s SERIAL shell dumpsys package dev.jhonatan.personalchat
```

For the ARM64 APK, the ABI list must include `arm64-v8a` and the SDK level must
be at least 24. The universal APK also supports `x86_64`.

If present, pull the existing base APK using the path reported by `pm path` and
inspect its certificate with `apksigner verify --print-certs`. A release certificate
cannot ordinarily update the previously debug-signed package. Android rejects it
with `INSTALL_FAILED_UPDATE_INCOMPATIBLE`; `adb install -r` cannot bypass this.
Stop before any uninstall or data clearing. Preserve and verify a separate backup
and restore procedure before deciding how to migrate valuable data; Android system
backup is not guaranteed to export this application's data.

On a fresh device, or after confirming matching signing identities, install:

```bash
adb -s SERIAL install -r /absolute/path/to/app-arm64-release.apk
adb -s SERIAL shell am start -W -n dev.jhonatan.personalchat/.MainActivity
```

Do not use `-d`, uninstall, or clear data as an installation workaround. Exercise
launch without Vite, Rust-backed SQLite persistence across restart, navigation,
Back handling, keyboard behaviour and disabled Android Artifact execution. On a
fresh isolated emulator only, install a second release signed with the same key
over synthetic saved data and confirm the data survives. Never perform destructive
continuity tests on a physical phone.

References: [Tauri Android signing](https://v2.tauri.app/distribute/sign/android/),
[Android app signing](https://developer.android.com/studio/publish/app-signing),
[apksigner](https://developer.android.com/tools/apksigner).
