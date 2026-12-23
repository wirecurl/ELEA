plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.serialization)
}

android {
    namespace = "elea.backup"
    compileSdk = 37

    defaultConfig {
        minSdk = 29
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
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

// Unit tests run on the computer, with the same SQLite built for it.
configurations.matching { it.name.endsWith("UnitTestRuntimeClasspath") }.configureEach {
    resolutionStrategy.dependencySubstitution {
        substitute(
            module(
                libs.androidx.sqlite.bundled
                    .get()
                    .toString(),
            ),
        ).using(
            module(
                libs.androidx.sqlite.jvm
                    .get()
                    .toString(),
            ),
        )
    }
}

dependencies {
    api(project(":core"))
    api(project(":media"))
    implementation(libs.androidx.sqlite.bundled)

    testImplementation(testFixtures(project(":media")))
    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    testImplementation(libs.okhttp.mockwebserver)
}
