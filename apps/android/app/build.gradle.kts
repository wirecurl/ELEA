plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

android {
    namespace = "elea.android"
    compileSdk {
        version =
            release(37) {
                minorApiLevel = 1
            }
    }

    defaultConfig {
        // Provisional: the id under which the app is published is not decided yet, and it cannot change afterwards.
        applicationId = "elea.android"
        minSdk = 29
        targetSdk = 37
        versionCode = 1
        versionName = "0.1.0"
        // Those that `engine` is built for. Other phones are to refuse the app rather than fail in it.
        ndk {
            abiFilters += setOf("arm64-v8a", "x86_64")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
    }

    androidResources {
        generateLocaleConfig = true
    }

    lint {
        warningsAsErrors = true
        // Newer versions of dependencies, and lint checks they ship that are too old to run, are no fault of a change.
        disable +=
            setOf("AndroidGradlePluginVersion", "GradleDependency", "NewerVersionAvailable", "ObsoleteLintCustomCheck")
    }
}

// Unit tests run on the computer, with the library `engine` builds for it.
tasks.withType<Test>().configureEach {
    dependsOn(":engine:cargoTestLibrary")
    val built = layout.settingsDirectory.dir("../../target/debug")
    inputs.file(built.file("libelea_android.so")).withPathSensitivity(PathSensitivity.NONE)
    systemProperty("java.library.path", built.asFile.path)
}

kotlin {
    compilerOptions {
        allWarningsAsErrors = true
    }
}

dependencies {
    implementation(project(":backup"))
    implementation(project(":core"))
    implementation(project(":engine"))
    implementation(project(":media"))
    implementation(project(":store"))
    implementation(platform(libs.compose.bom))
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.browser)
    implementation(libs.androidx.exifinterface)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.media3.exoplayer)
    implementation(libs.androidx.media3.okhttp)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.compose.material3)
    implementation(libs.compose.runtime.retain)
    implementation(libs.haze)
    implementation(libs.haze.blur)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
}
