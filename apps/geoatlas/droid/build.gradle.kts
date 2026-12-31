// AGP, Kotlin and SDK versions are the ones in Godot 4.8's own Android template.
plugins {
    id("com.android.library") version "8.13.2"
    id("org.jetbrains.kotlin.android") version "2.1.21"
}

android {
    namespace = "com.kbve.geoatlas.droid"
    compileSdk = 36
    buildToolsVersion = "36.1.0"
    defaultConfig { minSdk = 29 }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    compileOnly("org.godotengine:godot:4.8.0.stable")
    // Also in app/addons/geoatlas_droid/plugin.gd, which is what puts it in the APK.
    // The bundled model, so that text is read with no network.
    compileOnly("com.google.mlkit:text-recognition:16.0.1")
}
