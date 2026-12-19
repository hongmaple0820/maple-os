pluginManagement {
    val props = java.util.Properties()
    val localPropsFile = file("local.properties")
    if (localPropsFile.exists()) {
        localPropsFile.inputStream().use { props.load(it) }
    }
    val flutterSdk = props.getProperty("flutter.sdk") ?: System.getenv("FLUTTER_ROOT")
    if (flutterSdk != null && file("$flutterSdk/packages/flutter_tools/gradle").exists()) {
        includeBuild("$flutterSdk/packages/flutter_tools/gradle")
    }
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

plugins {
    id("dev.flutter.flutter-plugin-loader") version "1.0.0"
    id("com.android.application") version "8.6.1" apply false
    id("com.android.library") version "8.6.1" apply false
    id("org.jetbrains.kotlin.android") version "2.0.20" apply false
    id("org.jetbrains.kotlin.jvm") version "2.0.20" apply false
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.PREFER_PROJECT)
    repositories {
        google()
        mavenCentral()
        maven {
            url = uri("https://storage.googleapis.com/download.flutter.io")
        }
    }
}

rootProject.name = "magpie_deck_android"
include(":app", ":wearable-core", ":android-companion-core")
project(":android-companion-core").projectDir = file("../../../packages/android-companion-core")
