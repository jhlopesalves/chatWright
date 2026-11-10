# Android release APKs

The application identifier is `dev.jhonatan.personalchat`. Release APKs use
Tauri's release build, production frontend and Android CSP, including
`frame-src 'none'`. Debug builds keep their independent debug signing.

## Local signing identity

Reuse the established release key. Do not replace it, use the default Android
debug key, or generate a permanent identity without the owner's approval.
For direct APK distribution, future updates need the same signing identity.
Losing the key or its password prevents ordinary updates to existing installations.

After explicit approval, use the JDK's interactive `keytool` workflow. Choose
an unused path outside this repository and never overwrite an existing key:

```bash
umask 077
mkdir -p "$HOME/.local/share/chatwright-signing"
chmod 700 "$HOME/.local/share/chatwright-signing"
test ! -e "$HOME/.local/share/chatwright-signing/release.jks" &&
  keytool -genkeypair -v \
    -keystore "$HOME/.local/share/chatwright-signing/release.jks" \
    -storetype PKCS12 -keyalg RSA -keysize 3072 -validity 10000 \
    -alias chatwright-release
```

Enter passwords and certificate details interactively; do not put passwords in
shell arguments, history, logs or chat. The certificate subject is public in
the APK. With PKCS12, use the same store and key password.

Create `src-tauri/gen/android/keystore.properties` locally with an editor:

```properties
storeFile=/absolute/path/outside/the/repository/release.jks
keyAlias=chatwright-release
password=<keystore password>
```

For an existing JKS with a separate key password, add `keyPassword`. The format
is Java Properties: escape literal backslashes, including those in passwords,
as `\\`; avoid leading whitespace in values.

Protect both files before building:

```bash
chmod 600 /absolute/path/outside/the/repository/release.jks
chmod 600 src-tauri/gen/android/keystore.properties
git check-ignore -v src-tauri/gen/android/keystore.properties
```

Keystores (`*.jks`, `*.keystore`, `*.p12`) and signing properties are ignored.
Keep the private key outside the repository regardless. Release tasks validate
the private-key entry, passwords, certificate validity and owner-only permissions
on POSIX filesystems. Missing credentials and default debug identities fail the
release signing check. Gradle's configuration cache is disabled to avoid saving
passwords in its serialised configuration. Do not enable build scans or verbose
credential diagnostics for release builds. This process does not configure CI secrets.

Keep encrypted backups of the keystore in two independent secure locations,
and retain the alias, certificate SHA-256 fingerprint and passwords in a password
manager. Test recovery by checking a backup copy with `keytool -list -v`, using
interactive password entry. Never upload the key or signing properties with APKs
or build evidence.

Google Play App Signing is a separate future decision: an upload key authenticates
uploads while Google signs delivered APKs with the app signing key. If direct APK
and Play installations must update each other, plan their signing identity before
enrolment; a separately generated Play signing key does not automatically preserve
that continuity.

## Serial verification and build

Provide `JAVA_HOME`, `ANDROID_HOME`, `NDK_HOME` and the corresponding tools on
`PATH`. This machine's existing local setup is available through
`~/.local/share/chatwright-android-tools/env.sh`; source it in the build shell.
The repository pins Rust in `rust-toolchain.toml`. Install its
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

Compare the certificate SHA-256 digest with `keytool -list -v -keystore
/path/to/release.jks` (interactive password). Confirm the package identifier,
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
