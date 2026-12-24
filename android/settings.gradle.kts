pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "keascore-android"

include(":core")
// The Android module needs the Android SDK. Build only the JVM core with -Pkeascore.coreOnly=true.
if (providers.gradleProperty("keascore.coreOnly").orNull != "true") {
    include(":app")
}
