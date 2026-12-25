import com.android.build.api.artifact.SingleArtifact
import java.security.MessageDigest
import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

// The release key is not in the repository. Its file and passwords are in a
// properties file (storeFile, storePassword, keyAlias, keyPassword), by
// default ~/.config/keascore/release-signing.properties; -Pkeascore.signing=<file>
// names another. Without it, the release build is not signed. Keep a copy of
// the key: an update must have the key of the installed app.
val releaseSigning = Properties().apply {
    val file = (findProperty("keascore.signing") as String?)?.let(::file)
        ?: File(System.getProperty("user.home"), ".config/keascore/release-signing.properties")
    if (file.isFile) file.inputStream().use(::load)
}

// The version is the number of commits that changed the app (not only its tests or README), so it goes up with each
// new app, and a commit for the server alone makes no new version. Do not rewrite
// these commits: Android refuses an update with a lower number.
fun git(vararg args: String): String = providers.exec {
    workingDir(rootProject.file(".."))
    commandLine("git", *args, "--", "android", ":(exclude)android/README.md", ":(exclude)android/*/src/test/*")
    isIgnoreExitValue = true // before the first commit
}.standardOutput.asText.get().trim()
val appVersionCode = git("rev-list", "--count", "HEAD").toIntOrNull()?.coerceAtLeast(1) ?: 1
val appVersionName = "0.1.$appVersionCode"
val appCommit = git("log", "-1", "--format=%h", "--abbrev=7")
val appBuiltAt = git("log", "-1", "--format=%cI") // of the commit: the same source gives the same APK

android {
    namespace = "app.keascore.android"
    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }

    defaultConfig {
        applicationId = "app.keascore.android"
        minSdk = 26
        targetSdk = 37
        versionCode = appVersionCode
        versionName = appVersionName
        buildConfigField("String", "GIT_COMMIT", "\"$appCommit\"")
        buildConfigField("String", "BUILT_AT", "\"$appBuiltAt\"")
    }

    signingConfigs {
        if (!releaseSigning.isEmpty) {
            create("release") {
                storeFile = file(releaseSigning.getProperty("storeFile"))
                storePassword = releaseSigning.getProperty("storePassword")
                keyAlias = releaseSigning.getProperty("keyAlias")
                keyPassword = releaseSigning.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.findByName("release")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        resources.excludes += setOf("/META-INF/{AL2.0,LGPL2.1}", "/META-INF/versions/9/OSGI-INF/MANIFEST.MF")
    }
}

/** Puts the signed release APK and its build information in one folder, for the server's KEASCORE_APK_DIR. */
abstract class PublishApk : DefaultTask() {
    @get:InputDirectory abstract val apkDir: DirectoryProperty

    @get:Input abstract val versionCode: Property<Int>

    @get:Input abstract val versionName: Property<String>

    @get:Input abstract val commit: Property<String>

    @get:Input abstract val builtAt: Property<String>

    @get:OutputDirectory abstract val out: DirectoryProperty

    @TaskAction
    fun publish() {
        val apk = apkDir.get().asFile.listFiles()!!.single { it.extension == "apk" }
        check("unsigned" !in apk.name) { "The release APK is not signed: there is no release-signing.properties." }
        val dir = out.get().asFile
        val bytes = apk.readBytes()
        dir.resolve("keascore.apk").writeBytes(bytes)
        val sha256 = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
        dir.resolve("keascore.json").writeText(
            """{"version_code": ${versionCode.get()}, "version_name": "${versionName.get()}", "commit": "${commit.get()}", """ +
                """"built_at": "${builtAt.get()}", "size": ${bytes.size}, "sha256": "$sha256"}""" + "\n",
        )
    }
}

androidComponents {
    onVariants(selector().withBuildType("release")) { variant ->
        tasks.register<PublishApk>("publishApk") {
            apkDir.set(variant.artifacts.get(SingleArtifact.APK))
            versionCode.set(appVersionCode)
            versionName.set(appVersionName)
            commit.set(appCommit)
            builtAt.set(appBuiltAt)
            out.set(layout.buildDirectory.dir("publish"))
        }
    }
}

dependencies {
    implementation(project(":core"))

    implementation(libs.coroutines.android)
    implementation(libs.core.ktx)
    implementation(libs.activity.compose)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.work.runtime)

    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.icons)
    implementation(libs.compose.ui.tooling.preview)
    debugImplementation(libs.compose.ui.tooling)
}
