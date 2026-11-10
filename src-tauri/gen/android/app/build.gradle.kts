import java.io.File
import java.nio.file.Files
import java.security.KeyStore
import java.security.MessageDigest
import java.security.PrivateKey
import java.security.cert.X509Certificate
import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// Reject an explicit cache override before reading any signing secrets. AGP
// retains passwords in its model, so task-level cache exclusions are insufficient.
check(!gradle.startParameter.isConfigurationCacheRequested) {
    "Android signing requires --no-configuration-cache; signing secrets must not be serialised."
}

val repositoryDirectory = rootProject.projectDir.resolve("../../..").canonicalFile
val approvedCertificateSha256 = "620039eb4eb68ff37d90a17e3526fcd117988b80c613d0d1b1b966d2a4a595f3"
val signingPropertiesPath = providers.environmentVariable("CHATWRIGHT_ANDROID_SIGNING_PROPERTIES").orNull
// One explicit source, with no legacy fallback that could select another key.
// Invalid settings are reported by release tasks; debug signing is independent.
val signingPropertiesFile = signingPropertiesPath?.takeIf { it.isNotBlank() }?.let {
    runCatching { File(it).takeIf { path -> path.isAbsolute }?.canonicalFile }.getOrNull()
}
fun isProtectedSigningFile(file: File): Boolean = runCatching {
    val path = file.toPath()
    file.isFile && !path.startsWith(repositoryDirectory.toPath()) &&
        (!Files.getFileStore(path).supportsFileAttributeView("posix") ||
            Files.getPosixFilePermissions(path).none {
                it.name.startsWith("GROUP_") || it.name.startsWith("OTHERS_")
            })
}.getOrDefault(false)

val signingProperties = Properties()
val signingPropertiesReadable = signingPropertiesFile != null &&
    isProtectedSigningFile(signingPropertiesFile) && runCatching {
        signingPropertiesFile.inputStream().use { signingProperties.load(it) }
    }.isSuccess
val signingStoreFile = signingProperties.getProperty("storeFile")
    ?.takeIf { it.isNotBlank() }
    ?.let { runCatching { File(it).takeIf { path -> path.isAbsolute }?.canonicalFile }.getOrNull() }

val validateReleaseCredentials = tasks.register("validateReleaseCredentials") {
    group = "verification"
    description = "Validate local Android release credentials without logging secrets"
    doLast {
        val guidance = "Set CHATWRIGHT_ANDROID_SIGNING_PROPERTIES to an absolute, external signing.properties path as described in ANDROID_RELEASE.md."
        check(signingPropertiesReadable) {
            "Android release signing credentials are missing, malformed, unreadable or unprotected; use owner-only permissions (chmod 600) outside the repository. $guidance"
        }
        for (name in listOf("storeFile", "keyAlias", "password")) {
            check(!signingProperties.getProperty(name).isNullOrBlank()) {
                "Android release signing is missing '$name'. $guidance"
            }
        }
        val store = signingStoreFile
        check(store != null && isProtectedSigningFile(store)) {
            "The Android release keystore must be an existing absolute file outside the repository with owner-only permissions (chmod 600). $guidance"
        }
        // Check both passwords and the certificate before AGP packages anything.
        // Do not include provider exceptions: their messages may contain local data.
        val certificateSha256 = runCatching {
            val password = signingProperties.getProperty("password").toCharArray()
            val keyPassword = signingProperties.getProperty("keyPassword", signingProperties.getProperty("password")).toCharArray()
            try {
                val storeContents = KeyStore.getInstance(store, password)
                val alias = signingProperties.getProperty("keyAlias")
                check(storeContents.getKey(alias, keyPassword) is PrivateKey)
                val certificate = storeContents.getCertificate(alias) as X509Certificate
                certificate.checkValidity()
                check(!certificate.subjectX500Principal.name.contains("CN=Android Debug", ignoreCase = true))
                check(!alias.equals("androiddebugkey", ignoreCase = true))
                MessageDigest.getInstance("SHA-256").digest(certificate.encoded)
                    .joinToString("") { "%02x".format(it.toInt() and 0xff) }
            } finally {
                password.fill('\u0000')
                keyPassword.fill('\u0000')
            }
        }.getOrNull()
        check(certificateSha256 != null) {
            "Android release signing failed: check the keystore, alias, passwords and certificate validity; Android debug identities are prohibited. $guidance"
        }
        check(certificateSha256 == approvedCertificateSha256) {
            "Android release signing identity mismatch: the certificate SHA-256 must be $approvedCertificateSha256. Restore the approved ChatWright keystore; do not generate or substitute a signing key."
        }
    }
}

// Cover direct APK packaging, AAB signing/packaging and their lifecycle tasks.
tasks.matching {
    it.name.contains("Release") && listOf("validateSigning", "package", "sign", "assemble", "bundle")
        .any { prefix -> it.name.startsWith(prefix) }
}
    .configureEach { dependsOn(validateReleaseCredentials) }

android {
    compileSdk = 37
    namespace = "dev.jhonatan.personalchat"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "dev.jhonatan.personalchat"
        minSdk = 24
        targetSdk = 37
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    signingConfigs {
        create("release") {
            storeFile = signingStoreFile
            storePassword = signingProperties.getProperty("password")
            keyAlias = signingProperties.getProperty("keyAlias")
            keyPassword = signingProperties.getProperty("keyPassword", storePassword)
        }
    }
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfig = signingConfigs.getByName("release")
            isDebuggable = false
            isJniDebuggable = false
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))
