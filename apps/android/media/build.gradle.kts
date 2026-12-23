plugins {
    alias(libs.plugins.android.library)
}

android {
    namespace = "elea.media"
    compileSdk = 37

    defaultConfig {
        minSdk = 29
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testFixtures {
        enable = true
    }

    lint {
        warningsAsErrors = true
        // Newer versions of dependencies, and lint checks they ship that are too old to run, are no fault of a change.
        disable +=
            setOf("AndroidGradlePluginVersion", "GradleDependency", "NewerVersionAvailable", "ObsoleteLintCustomCheck")
    }
}

kotlin {
    explicitApi()
    compilerOptions {
        allWarningsAsErrors = true
    }
}

dependencies {
    api(libs.kotlinx.coroutines.core)
    implementation(libs.androidx.exifinterface)

    testImplementation(libs.junit)
}
