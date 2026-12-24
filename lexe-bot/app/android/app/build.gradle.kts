plugins {
    id("com.android.application")
    id("kotlin-android")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

android {
    namespace = "bot.lexe.app"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = "28.2.13676358"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = JavaVersion.VERSION_17.toString()
    }

    defaultConfig {
        // Non-prod flavors append a suffix to this ID.
        applicationId = "bot.lexe.app"
        // The Rust build hook in ../../../app_rs_dart/hook/build.dart uses
        // this minimum Android SDK version too.
        minSdk = 24
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    // CI can supply a PKCS12 keystore for staging or prod via
    // LEXE_BOT_<FLAVOR>_KEYSTORE. The key alias is the flavor name. Both
    // the keystore and key use LEXE_BOT_<FLAVOR>_KEYSTORE_PASSWORD.
    // Google Play uses this key to verify uploads and signs the apps it
    // distributes with its own key.
    signingConfigs {
        for (flavor in listOf("staging", "prod")) {
            val env = "LEXE_BOT_${flavor.uppercase()}_KEYSTORE"
            val keystore = System.getenv(env) ?: continue
            create(flavor) {
                val password = System.getenv("${env}_PASSWORD")
                storeFile = file(keystore)
                storePassword = password
                keyAlias = flavor
                keyPassword = password
            }
        }
    }

    flavorDimensions += "default"

    // Each flavor has its own app ID and name and can be installed alongside
    // the others. See lib/cfg.dart for which client each flavor runs.
    // Prod uses the store app ID and name and needs its own signing key.
    // Staging release builds use the staging key if CI supplies it, or the
    // debug key otherwise. Design and dev use the debug key for releases.
    // Debug builds use the debug key.
    productFlavors {
        val debugKey = signingConfigs.getByName("debug")
        create("design") {
            dimension = "default"
            resValue(type = "string", name = "app_name", value = "lexe.bot Design")
            applicationIdSuffix = ".design"
            versionNameSuffix = "-design"
            signingConfig = debugKey
        }
        create("dev") {
            dimension = "default"
            resValue(type = "string", name = "app_name", value = "lexe.bot Dev")
            applicationIdSuffix = ".dev"
            versionNameSuffix = "-dev"
            signingConfig = debugKey
        }
        create("staging") {
            dimension = "default"
            resValue(type = "string", name = "app_name", value = "lexe.bot Staging")
            applicationIdSuffix = ".staging"
            versionNameSuffix = "-staging"
            signingConfig = signingConfigs.findByName("staging") ?: debugKey
        }
        create("prod") {
            dimension = "default"
            resValue(type = "string", name = "app_name", value = "lexe.bot")
            signingConfig = signingConfigs.findByName("prod")
        }
    }
}

// Flutter's Gradle plugin adds an empty CMake build to make AGP fetch the NDK.
// AGP shares that build across flavors of the same build type and ties it to
// one flavor's tasks, so other flavors can run some prod tasks too. Require
// the prod key only when the task graph packages or signs the prod app, and
// fail before any task runs if the key is missing.
gradle.taskGraph.whenReady {
    val prodPackaging = Regex(
        "(package|sign)Prod(Debug|Profile|Release)(Bundle|UniversalApk)?"
    )
    val packagesProd = allTasks.any { it.name.matches(prodPackaging) }
    if (packagesProd && android.signingConfigs.findByName("prod") == null) {
        throw GradleException("Set LEXE_BOT_PROD_KEYSTORE to the keystore path before packaging or signing the prod app")
    }
}

flutter {
    source = "../.."
}
