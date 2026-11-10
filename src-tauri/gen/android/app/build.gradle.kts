import java.nio.file.Files
import java.security.KeyStore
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

// Tauri's local signing file is ignored by Git. Missing/invalid release settings
// are checked by release tasks only, so debug builds remain independent.
val signingPropertiesFile = rootProject.file("keystore.properties")
val signingProperties = Properties()
val signingPropertiesReadable = runCatching {
    if (signingPropertiesFile.isFile) {
        signingPropertiesFile.inputStream().use { signingProperties.load(it) }
    }
}.isSuccess
val signingStoreFile = signingProperties.getProperty("storeFile")
    ?.takeIf { it.isNotBlank() }
    ?.let { runCatching { rootProject.file(it).canonicalFile }.getOrNull() }
val repositoryDirectory = rootProject.projectDir.resolve("../../..").canonicalFile

val validateReleaseCredentials = tasks.register("validateReleaseCredentials") {
    group = "verification"
    description = "Validate local Android release credentials without logging secrets"
    doLast {
        val guidance = "Configure src-tauri/gen/android/keystore.properties as described in ANDROID_RELEASE.md."
        check(signingPropertiesFile.isFile && signingPropertiesReadable) {
            "Android release signing credentials are missing or unreadable. $guidance"
        }
        for (name in listOf("storeFile", "keyAlias", "password")) {
            check(!signingProperties.getProperty(name).isNullOrBlank()) {
                "Android release signing is missing '$name'. $guidance"
            }
        }
        val store = signingStoreFile
        check(store != null && store.isFile && !store.toPath().startsWith(repositoryDirectory.toPath())) {
            "The Android release keystore must be an existing file outside the repository. $guidance"
        }
        for (file in listOf(signingPropertiesFile, store)) {
            if (Files.getFileStore(file.toPath()).supportsFileAttributeView("posix")) {
                val permissions = Files.getPosixFilePermissions(file.toPath())
                check(permissions.none { it.name.startsWith("GROUP_") || it.name.startsWith("OTHERS_") }) {
                    "Protect the signing properties and keystore with owner-only permissions (chmod 600)."
                }
            }
        }
        // Check both passwords and the certificate before AGP packages anything.
        // Do not include provider exceptions: their messages may contain local data.
        val valid = runCatching {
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
            } finally {
                password.fill('\u0000')
                keyPassword.fill('\u0000')
            }
        }.isSuccess
        check(valid) {
            "Android release signing failed: check the keystore, alias, passwords and certificate validity; Android debug identities are prohibited. $guidance"
        }
    }
}

tasks.matching { it.name.startsWith("validateSigning") && it.name.endsWith("Release") }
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
