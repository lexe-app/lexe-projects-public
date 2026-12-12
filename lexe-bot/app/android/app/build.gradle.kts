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
        // Each flavor but prod suffixes it.
        applicationId = "bot.lexe.app"
        // Which `../../../app_rs_dart/hook/build.dart` builds the Rust
        // library for too.
        minSdk = 24
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    // Staging's and prod's own keys, where CI gives them: for each, the
    // PKCS12 keystore at $LEXE_BOT_<FLAVOR>_KEYSTORE, whose password is its
    // key's too, in $LEXE_BOT_<FLAVOR>_KEYSTORE_PASSWORD, with the key under
    // the flavor's name. Google Play takes it as the app's upload key, and
    // signs what it installs with a key of its own.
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

    // Which client the app runs, as `lib/cfg.dart` says. Each flavor installs
    // apart, under an id and a name of its own; prod's are the store's. A
    // release is signed with its flavor's key: the debug key, as store
    // signing is out of scope, but for staging's own where CI gives it, and
    // prod's, which a prod build can't do without. A debug build has the
    // debug key.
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

// Flutter's Gradle plugin adds an empty CMake build so that AGP fetches the
// NDK, and AGP shares it among a build type's flavors, tied to one flavor's
// tasks. So other flavors' builds run some of prod's tasks too. The store's
// app is signed with prod's key alone, so a build that would package or sign
// a prod app without it fails before any task runs.
gradle.taskGraph.whenReady {
    val prodPackaging = Regex(
        "(package|sign)Prod(Debug|Profile|Release)(Bundle|UniversalApk)?"
    )
    val packagesProd = allTasks.any { it.name.matches(prodPackaging) }
    if (packagesProd && android.signingConfigs.findByName("prod") == null) {
        throw GradleException("A prod build needs LEXE_BOT_PROD_KEYSTORE")
    }
}

flutter {
    source = "../.."
}
