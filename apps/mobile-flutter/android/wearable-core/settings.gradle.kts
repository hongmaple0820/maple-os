pluginManagement {
    plugins {
        id("org.jetbrains.kotlin.jvm") version "2.0.20"
    }
    repositories {
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.PREFER_SETTINGS)
    repositories {
        mavenCentral()
    }
}

rootProject.name = "wearable-core"
