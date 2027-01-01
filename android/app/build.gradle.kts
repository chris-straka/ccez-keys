plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// The Rust core (../../core): built for the phone (arm64) and the
// emulator (x86_64) with cargo-ndk, then read by uniffi-bindgen for the
// Kotlin bindings. Gradle reruns either only when the core changes.
val coreDir = rootProject.layout.projectDirectory.dir("../core")
val dataDir = rootProject.layout.projectDirectory.dir("../data")
val rustJniLibs = layout.buildDirectory.dir("rustJniLibs")
val uniffiKotlin = layout.buildDirectory.dir("generated/uniffi")
val coreInputs = listOf("src", "Cargo.toml", "uniffi.toml")
// The workspace's target folder (../target), or CARGO_TARGET_DIR.
// Processors to build for: the phone (arm64) always; the emulator (x86_64)
// unless CCEZ_KEYS_ABIS says otherwise (scripts/build.sh ships arm64 only:
// ML Kit's translator alone is 16 MB per processor).
val abis = (System.getenv("CCEZ_KEYS_ABIS") ?: "arm64-v8a,x86_64").split(',').map { it.trim() }.filter { it.isNotEmpty() }
val cargoTarget = System.getenv("CARGO_TARGET_DIR")?.let { file(it) } ?: rootProject.layout.projectDirectory.dir("../target").asFile

val buildRustCore by tasks.registering(Exec::class) {
    group = "rust"
    description = "Builds the Rust core for arm64-v8a and x86_64"
    workingDir(coreDir)
    coreInputs.forEach { inputs.files(coreDir.file(it).asFile) }
    inputs.dir(dataDir.dir("layouts"))
    inputs.file(dataDir.file("words/en.txt"))
    // Another target folder has no library yet.
    inputs.property("target", cargoTarget.absolutePath)
    inputs.file(dataDir.file("meanings.tsv"))
    outputs.dir(rustJniLibs)
    commandLine(
        "cargo", "ndk", *abis.flatMap { listOf("-t", it) }.toTypedArray(), "--platform", "26",
        "-o", rustJniLibs.get().asFile.absolutePath,
        "build", "--release", "--lib",
    )
}

val generateUniffiBindings by tasks.registering(Exec::class) {
    group = "rust"
    description = "Generates the Kotlin bindings for the Rust core"
    dependsOn(buildRustCore)
    workingDir(coreDir)
    coreInputs.forEach { inputs.files(coreDir.file(it).asFile) }
    outputs.dir(uniffiKotlin)
    commandLine(
        "cargo", "run", "-q", "--features", "cli", "--bin", "uniffi-bindgen", "--",
        "generate", "--no-format", "--language", "kotlin",
        "--library", cargoTarget.resolve("aarch64-linux-android/release/libccez_keys_core.so").absolutePath,
        "--out-dir", uniffiKotlin.get().asFile.absolutePath,
    )
}

android {
    namespace = "uk.ccez.keys"
    compileSdk = 37
    ndkVersion = "28.2.13676358"
    externalNativeBuild.cmake {
        path = file("src/main/cpp/CMakeLists.txt")
        version = "3.22.1"
    }

    defaultConfig {
        applicationId = "uk.ccez.keys"
        minSdk = 26
        targetSdk = 36
        versionCode = (System.getenv("CCEZ_KEYS_VERSION_CODE") ?: "1").toInt()
        versionName = System.getenv("CCEZ_KEYS_VERSION_NAME") ?: "0.1.0-dev"
        ndk { abiFilters += abis }
        externalNativeBuild.cmake {
            arguments += "-DANDROID_STL=c++_static"
            targets += listOf("keys_cohere", "translation_privacy")
        }
        // A Play Store build (CCEZ_KEYS_STORE=1) shows Donate (CCEZ_KEYS_DONATE_URL); the owner's own build doesn't.
        buildConfigField("boolean", "STORE", (System.getenv("CCEZ_KEYS_STORE") == "1").toString())
        buildConfigField("String", "DONATE_URL", "\"${System.getenv("CCEZ_KEYS_DONATE_URL") ?: ""}\"")
    }

    signingConfigs {
        // One key for every build (scripts/build.sh points at it), so each
        // APK installs over the last; without it, the debug key.
        val keystore = System.getenv("CCEZ_KEYS_KEYSTORE")?.let { file(it) }
        if (keystore != null && keystore.exists()) {
            create("release") {
                storeFile = keystore
                storePassword = System.getenv("CCEZ_KEYS_KEY_PASSWORD")
                keyAlias = "ccez-keys"
                keyPassword = System.getenv("CCEZ_KEYS_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
        // ccez-whisper's interface (src/main/aidl, a copy of that repo's).
        aidl = true
    }

    sourceSets.getByName("main") {
        jniLibs.directories.add(rustJniLibs.get().asFile.absolutePath)
        kotlin.directories.add(uniffiKotlin.get().asFile.absolutePath)
        // Word lists and faces (data/), read at run time.
        assets.directories.add(dataDir.asFile.absolutePath)
    }

    // These tables already contain gzip pages. Let AssetManager seek
    // directly to a word's page without inflating the entire index.
    androidResources { noCompress += "bin" }
    packaging { resources.excludes += "/META-INF/{AL2.0,LGPL2.1}" }
}

kotlin { jvmToolchain(21) }

tasks.named("preBuild") { dependsOn(generateUniffiBindings) }

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.autofill)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime)
    implementation(libs.androidx.savedstate)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.kotlinx.coroutines.android)
    implementation("uk.ccez:words-client:0.3.6")
    implementation("uk.ccez:words-offline:0.3.26")
    implementation("androidx.work:work-runtime:2.10.3")
    implementation("${libs.jna.get()}@aar")
    // The learning strip's translation, on the phone (a model per language).
    implementation(libs.mlkit.translate)
    // Which language a picture's text is in.
    implementation(libs.mlkit.langid)
    // Camera text: Latin, Chinese, Japanese, Korean (models from Play services on first use).
    implementation(libs.mlkit.text)
    implementation(libs.mlkit.text.chinese)
    implementation(libs.mlkit.text.japanese)
    implementation(libs.mlkit.text.korean)
    // Drawing a character you can't type (Japanese, Chinese).
    implementation(libs.mlkit.ink)
    implementation(libs.camerax.core)
    implementation(libs.camerax.camera2)
    implementation(libs.camerax.lifecycle)
    implementation(libs.camerax.view)
    testImplementation(libs.junit)
    testImplementation("org.json:json:20250517")
}
