// The client logic with no Android code: the API, the sync rules, and when to notify.
// Its tests run on a plain JVM.
plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.kotlin.serialization)
}

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    api(libs.coroutines.core)
    api(libs.serialization.json)
    api(libs.okhttp)

    testImplementation(libs.junit)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.okhttp.mockwebserver)
}

tasks.test {
    // Reads a running server: KEASCORE_TEST_URL=http://127.0.0.1:18090
    val url = System.getenv("KEASCORE_TEST_URL") ?: ""
    environment("KEASCORE_TEST_URL", url)
    inputs.property("keascoreTestUrl", url)
}
