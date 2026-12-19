plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("dev.flutter.flutter-gradle-plugin")
}

android {
    namespace = "top.hongmaple.magpiedeck"
    compileSdk = 36

    defaultConfig {
        applicationId = "top.hongmaple.magpiedeck"
        minSdk = 26
        targetSdk = 35
        versionCode = 301
        versionName = "3.0.0"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }

    signingConfigs {
        val keystorePath = System.getenv("MAGPIE_ANDROID_KEYSTORE_PATH")
        val keystorePassword = System.getenv("MAGPIE_ANDROID_KEYSTORE_PASSWORD")
        val keyAlias = System.getenv("MAGPIE_ANDROID_KEY_ALIAS")
        val keyPassword = System.getenv("MAGPIE_ANDROID_KEY_PASSWORD")
        if (!keystorePath.isNullOrBlank() &&
            !keystorePassword.isNullOrBlank() &&
            !keyAlias.isNullOrBlank() &&
            !keyPassword.isNullOrBlank() &&
            file(keystorePath).exists()
        ) {
            create("release") {
                storeFile = file(keystorePath)
                storePassword = keystorePassword
                this.keyAlias = keyAlias
                this.keyPassword = keyPassword
            }
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
            isMinifyEnabled = false
            isShrinkResources = false
        }
    }
}

flutter {
    source = "../.."
}

dependencies {
    implementation(project(":wearable-core"))
    implementation(project(":android-companion-core"))
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
}
