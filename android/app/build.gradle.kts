import java.util.Properties

plugins { id("com.android.application") }

// Which processors to build for: -Pabis=x86_64 is quicker for the emulator.
val abis = (findProperty("abis") as String? ?: "arm64-v8a,armeabi-v7a,x86_64").split(",")
val ndk = "28.2.13676358"
// -Psample builds the few fields that try typing and drawing, in place of the app.
val sample = hasProperty("sample")

android {
    namespace = "com.dhivalabs.denlomail"
    compileSdk = 36
    ndkVersion = ndk

    defaultConfig {
        applicationId = "com.dhivalabs.denlomail"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += abis }
        // Its own name, so it never takes the place of the app.
        if (sample) applicationIdSuffix = ".sample"
    }
    // android/keystore.properties names the upload key and stays out of git:
    // storeFile, keyAlias and passwordFile. Without it a build gets the test key,
    // which installs on any phone but isn't taken by Google Play.
    val upload = rootProject.file("keystore.properties").takeIf { it.exists() }?.let { file ->
        val named = Properties().apply { file.inputStream().use { load(it) } }
        signingConfigs.create("upload") {
            storeFile = file(named.getProperty("storeFile"))
            storePassword = file(named.getProperty("passwordFile")).readText().trim()
            keyAlias = named.getProperty("keyAlias")
            keyPassword = storePassword
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = upload ?: signingConfigs.getByName("debug")
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    // cargo-ndk also copies this library, which is already inside the app's own.
    packaging { jniLibs.excludes += "**/libandroid_native_keyring_store*.so" }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets["main"].jniLibs.directories.add("build/rust")
}

dependencies { implementation("org.rustls:rustls-platform-verifier:0.2.0") }

val rust = tasks.register<Exec>("rust") {
    description = "Builds the Rust half of the app with cargo-ndk"
    // Nothing of an earlier build may get into the package.
    val out = layout.buildDirectory.dir("rust").get().asFile
    doFirst { out.deleteRecursively() }
    workingDir = rootDir.resolve("..")
    val sdk = androidComponents.sdkComponents.sdkDirectory.get().asFile
    environment("ANDROID_HOME", sdk)
    environment("ANDROID_NDK_HOME", sdk.resolve("ndk/$ndk"))
    environment("ANDROID_NDK_ROOT", sdk.resolve("ndk/$ndk"))
    commandLine(
        listOf("cargo", "ndk", "--platform", "26") + abis.flatMap { listOf("-t", it) } +
            listOf("-o", out.path, "build", "--release", "-p", "denlomail-android") +
            if (sample) listOf("--no-default-features", "--features", "sample") else emptyList(),
    )
}
tasks.named("preBuild") { dependsOn(rust) }
