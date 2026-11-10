"""Exercise the real Gradle signing guard using disposable external credentials.

Source the local Android toolchain environment, then run this file with Python.
No production credentials are read. Keys and randomly generated test passwords
exist only in an owner-only temporary directory and are removed on exit.
"""

from __future__ import annotations

import os
import secrets
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ANDROID = ROOT / "src-tauri/gen/android"
VARIABLE = "CHATWRIGHT_ANDROID_SIGNING_PROPERTIES"


def main() -> None:
    """Reject broken credentials and certificate drift through actual AGP tasks."""
    if not shutil.which("java") or not shutil.which("keytool"):
        raise SystemExit("Source the Android toolchain environment first (JAVA_HOME/PATH).")

    environment = dict(os.environ)
    environment.pop(VARIABLE, None)
    with tempfile.TemporaryDirectory(prefix="chatwright-signing-test-") as name:
        directory = Path(name)
        password = secrets.token_urlsafe(32)
        password_file = directory / "test-password"
        password_file.touch(mode=0o600)
        password_file.write_text(password + "\n")
        store = directory / "unapproved.p12"
        generated = subprocess.run(
            [
                "keytool",
                "-genkeypair",
                "-keystore",
                str(store),
                "-storetype",
                "PKCS12",
                "-alias",
                "chatwright-release",
                "-keyalg",
                "RSA",
                "-keysize",
                "2048",
                "-validity",
                "2",
                "-dname",
                "CN=Disposable Signing Regression",
                "-storepass:file",
                str(password_file),
                "-keypass:file",
                str(password_file),
            ],
            capture_output=True,
            timeout=45,
            check=False,
        )
        if generated.returncode:
            raise AssertionError("Could not create disposable external test identity")
        store.chmod(0o600)
        properties = directory / "signing.properties"
        properties.touch(mode=0o600)

        def configure(**overrides: str | None) -> None:
            values = {
                "storeFile": str(store),
                "keyAlias": "chatwright-release",
                "password": password,
            }
            values.update(overrides)
            properties.write_text(
                "".join(f"{key}={value}\n" for key, value in values.items() if value is not None)
            )

        def gradle(
            label: str,
            expected: str | None,
            path: str | None = str(properties),
            task: str = ":app:validateSigningArm64Release",
            extra: tuple[str, ...] = (),
        ) -> str:
            env = dict(environment)
            if path is not None:
                env[VARIABLE] = path
            result = subprocess.run(
                [str(ANDROID / "gradlew"), "--console=plain", task, *extra],
                cwd=ANDROID,
                env=env,
                capture_output=True,
                text=True,
                timeout=180,
                check=False,
            )
            output = result.stdout + result.stderr
            if password in output:
                raise AssertionError(f"{label}: Gradle exposed a credential")
            if expected is None:
                if result.returncode:
                    raise AssertionError(f"{label}: Gradle unexpectedly failed")
            elif not result.returncode or expected not in output:
                raise AssertionError(f"{label}: expected signing rejection was absent")
            print(f"PASS {label}", flush=True)
            return output

        configure()
        gradle("unset path has no legacy fallback", "credentials are missing", path=None)
        gradle("missing properties", "credentials are missing", path=str(directory / "absent"))
        gradle("relative properties path", "credentials are missing", path="signing.properties")
        gradle(
            "properties inside repository",
            "credentials are missing",
            path=str(ROOT / "package.json"),
        )
        properties.write_text("password=\\uZZZZ\n")
        gradle("malformed Java Properties", "credentials are missing")
        configure(password=None)
        gradle("missing password", "missing 'password'")
        configure(storeFile=str(ROOT / "package.json"))
        gradle("keystore inside repository", "keystore must be")
        configure(storeFile="relative.p12")
        gradle("relative keystore path", "keystore must be")
        configure()
        properties.chmod(0o644)
        gradle("readable-by-others properties", "credentials are missing")
        properties.chmod(0o600)
        store.chmod(0o644)
        gradle("readable-by-others keystore", "keystore must be")
        store.chmod(0o600)
        configure(password=secrets.token_urlsafe(32))
        gradle("wrong store password", "Android release signing failed")
        configure(keyPassword=secrets.token_urlsafe(32))
        gradle("wrong key password", "Android release signing failed")
        configure(keyAlias="absent-alias")
        gradle("wrong alias", "Android release signing failed")
        configure()
        gradle("valid private key with wrong certificate", "signing identity mismatch")
        gradle(
            "APK packaging rejects wrong certificate",
            "signing identity mismatch",
            task=":app:packageArm64Release",
        )
        gradle(
            "AAB signing rejects wrong certificate",
            "signing identity mismatch",
            task=":app:signArm64ReleaseBundle",
        )
        gradle(
            "explicit configuration cache refused",
            "requires --no-configuration-cache",
            extra=("--configuration-cache",),
        )
        gradle(
            "debug without release credentials",
            None,
            path=None,
            task=":app:validateSigningArm64Debug",
        )
        properties.write_text("password=\\uZZZZ\n")
        gradle(
            "debug with malformed release credentials",
            None,
            task=":app:validateSigningArm64Debug",
        )
        configure()
        for task in (
            "packageArm64Release",
            "packageArm64ReleaseBundle",
            "signArm64ReleaseBundle",
        ):
            output = gradle(
                f"{task} guard dependency", None, task=f":app:{task}", extra=("--dry-run",)
            )
            guard = ":app:validateReleaseCredentials SKIPPED"
            target = f":app:{task} SKIPPED"
            if guard not in output or output.index(guard) > output.index(target):
                raise AssertionError(f"{task}: signing guard missing before packaging")


if __name__ == "__main__":
    main()
