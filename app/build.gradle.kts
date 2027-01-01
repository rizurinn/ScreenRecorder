import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins { alias(libs.plugins.android.application) }

android {
  namespace = "dev.rizurinn.rustcorder"
  compileSdk { version = release(36) { minorApiLevel = 1 } }
  ndkVersion = "28.2.13676358"

  defaultConfig {
    applicationId = "dev.rizurinn.rustcorder"
    minSdk = 29
    targetSdk = 36
    versionCode = 1
    versionName = "1.0"
  }

  signingConfigs {
    create("release") {
      val keystorePath = System.getenv("KEYSTORE_PATH") ?: "${rootDir}/my-upload-key.jks"
      storeFile = file(keystorePath)
      storePassword = System.getenv("STORE_PASSWORD")
      keyAlias = "upload"
      keyPassword = System.getenv("KEY_PASSWORD")
    }
    create("debugConfig") {
      storeFile = file("${rootDir}/debug.keystore")
      storePassword = "android"
      keyAlias = "androiddebugkey"
      keyPassword = "android"
    }
  }

  // One APK per ABI. The emulator ABI is only added with -PwithX86.
  splits {
    abi {
      isEnable = true
      reset()
      include("arm64-v8a", "armeabi-v7a")
      if (providers.gradleProperty("withX86").isPresent) include("x86_64")
      isUniversalApk = false
    }
  }

  packaging {
    // Compressed libraries make both the download and the installed app smaller here.
    jniLibs.useLegacyPackaging = true
    resources.excludes += "kotlin/**"
  }

  buildTypes {
    release {
      isMinifyEnabled = true
      isShrinkResources = true
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
      signingConfig = signingConfigs.getByName("release")
    }
    debug {
      signingConfig = signingConfigs.getByName("debugConfig")
    }
  }
}

// FileProvider only.
dependencies { implementation(libs.androidx.core) }

/** Builds the Rust library for every supported ABI. */
abstract class CargoBuild @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
  @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
  @get:Internal abstract val crate: DirectoryProperty
  @get:Internal abstract val ndk: DirectoryProperty
  @get:Input abstract val minSdk: Property<Int>
  @get:OutputDirectory abstract val output: DirectoryProperty

  @TaskAction
  fun build() {
    val bin = ndk.get().dir("toolchains/llvm/prebuilt").asFile.listFiles()!!.first { it.isDirectory }.resolve("bin")
    // ABI, Rust target, clang prefix
    val targets = listOf(
      Triple("arm64-v8a", "aarch64-linux-android", "aarch64-linux-android"),
      Triple("armeabi-v7a", "armv7-linux-androideabi", "armv7a-linux-androideabi"),
      Triple("x86_64", "x86_64-linux-android", "x86_64-linux-android"),
    )
    exec.exec {
      workingDir = crate.get().asFile
      commandLine(listOf("cargo", "build", "--release", "--locked") + targets.flatMap { listOf("--target", it.second) })
      targets.forEach { (_, target, clang) ->
        val key = target.uppercase().replace('-', '_')
        environment("CARGO_TARGET_${key}_LINKER", bin.resolve("$clang${minSdk.get()}-clang").path)
      }
    }
    targets.forEach { (abi, target, _) ->
      crate.get().file("target/$target/release/librecorder.so").asFile
        .copyTo(output.get().file("$abi/librecorder.so").asFile, overwrite = true)
    }
  }
}

androidComponents {
  onVariants { variant ->
    val cargo = tasks.register<CargoBuild>("cargoBuild${variant.name.replaceFirstChar(Char::uppercase)}") {
      crate = rootProject.layout.projectDirectory.dir("rust")
      sources.from(crate.dir("src"), crate.file("Cargo.toml"), crate.file("Cargo.lock"))
      ndk = sdkComponents.ndkDirectory
      minSdk = variant.minSdk.apiLevel
    }
    variant.sources.jniLibs?.addGeneratedSourceDirectory(cargo, CargoBuild::output)
  }
}
