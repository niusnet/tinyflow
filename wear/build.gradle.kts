import groovy.json.JsonSlurper

plugins {
    id("com.android.application") version "9.5.2"
}

// The watch and the phone app always share one version.
val version = (JsonSlurper().parse(file("../src-tauri/tauri.conf.json")) as Map<*, *>)["version"] as String
val (major, minor, patch) = version.split(".").map(String::toInt)

// build.sh writes the native libraries and the models here.
val nativeOutput = layout.buildDirectory.dir("native")

val sharedSources = tasks.register<Sync>("sharedSources") {
    from("../android-ime/DictationRecorder.kt")
    into(layout.buildDirectory.dir("shared"))
}

android {
    namespace = "app.tinyflow.dictation"
    compileSdk = 37
    defaultConfig {
        applicationId = "app.tinyflow.dictation"
        minSdk = 30
        targetSdk = 37
        // Above the phone's codes: Google Play needs different ones for the same application ID.
        versionCode = 100_000_000 + major * 1_000_000 + minor * 1_000 + patch
        versionName = version
    }
    buildTypes.getByName("release") {
        isMinifyEnabled = true
        isShrinkResources = true
        proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
    }
    sourceSets.getByName("main") {
        res.directories.add(file("../src-tauri/icons/android").path)
        kotlin.directories.add(layout.buildDirectory.dir("shared").get().asFile.path)
        jniLibs.directories.add(nativeOutput.get().dir("jniLibs").asFile.path)
        assets.directories.add(nativeOutput.get().dir("assets").asFile.path)
    }
    // Uncompressed, so the app can check the size of an installed model.
    androidResources.noCompress += listOf("tzf", "onnx")
}

tasks.named("preBuild") { dependsOn(sharedSources) }

dependencies {
    implementation("androidx.annotation:annotation:1.9.1")
    implementation("androidx.wear.tiles:tiles:1.4.1")
    implementation("androidx.wear.protolayout:protolayout:1.2.1")
    implementation("androidx.wear.protolayout:protolayout-expression:1.2.1")
    implementation("androidx.wear.watchface:watchface-complications-data-source:1.2.1")
    implementation("com.google.guava:guava:33.3.1-android")
    implementation("com.google.android.gms:play-services-wearable:18.2.0")
}
