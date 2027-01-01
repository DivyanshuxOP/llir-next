import java.io.File

plugins {
    id("com.android.application")
}

val llirGenDir: File = layout.buildDirectory.dir("generated/llir").get().asFile
val llirSourceFile: File = file("src/main/llir/module.llir")
val llirGeneratedC = File(llirGenDir, "src/llir_module.c")
val llirGeneratedH = File(llirGenDir, "include/llir_module.h")

val generateLlirModule by tasks.registering(Exec::class) {
    inputs.file(llirSourceFile)
    outputs.files(llirGeneratedC, llirGeneratedH)

    val configuredBin = (project.findProperty("llircBin") as String?)
        ?: System.getenv("LLIRC_BIN")
        ?: "llirc"
    val executableName = if (System.getProperty("os.name").startsWith("Windows") &&
        !configuredBin.endsWith(".exe", ignoreCase = true)) "$configuredBin.exe" else configuredBin
    val explicitPath = File(executableName).isAbsolute ||
        executableName.contains('/') || executableName.contains('\\')
    val compiler = (if (explicitPath) listOf(file(executableName)) else
        (System.getenv("PATH") ?: "").split(File.pathSeparatorChar)
            .filter { it.isNotBlank() }.map { File(it, executableName) })
        .firstOrNull { it.isFile && it.canExecute() }?.canonicalFile
        ?: throw GradleException("LLIR compiler not found: $configuredBin. Set -PllircBin to its absolute path.")
    inputs.property("llircCommand", compiler.absolutePath)
    inputs.file(compiler)

    doFirst {
        llirGeneratedC.parentFile.mkdirs()
        llirGeneratedH.parentFile.mkdirs()
    }

    commandLine(
        compiler.absolutePath,
        llirSourceFile.absolutePath,
        "-c",
        "--library",
        "--target=android",
        "--header",
        llirGeneratedH.absolutePath,
        "-o",
        llirGeneratedC.absolutePath,
    )
}

android {
    namespace = "dev.llir.template"
    compileSdk = 36
    ndkVersion = "29.0.13846066"

    defaultConfig {
        applicationId = "dev.llir.template"
        minSdk = 29
        targetSdk = 36
        versionCode = 1
        versionName = "1.0.0"

        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }

        externalNativeBuild {
            cmake {
                arguments += listOf("-DLLIR_GEN_DIR=${llirGenDir.absolutePath.replace('\\', '/')}")
            }
        }
    }

    signingConfigs {
        create("release") {
            val storePath = System.getenv("LLIR_RELEASE_KEYSTORE")
            val storePass = System.getenv("LLIR_RELEASE_KEYSTORE_PASSWORD")
            val keyAliasVal = System.getenv("LLIR_RELEASE_KEY_ALIAS")
            val keyPass = System.getenv("LLIR_RELEASE_KEY_PASSWORD")
            if (!storePath.isNullOrBlank() && !storePass.isNullOrBlank() &&
                !keyAliasVal.isNullOrBlank() && !keyPass.isNullOrBlank()
            ) {
                storeFile = file(storePath)
                storePassword = storePass
                keyAlias = keyAliasVal
                keyPassword = keyPass
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            ndk {
                debugSymbolLevel = "FULL"
            }
            val releaseCfg = signingConfigs.findByName("release")
            if (releaseCfg?.storeFile != null) {
                signingConfig = releaseCfg
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = "3.22.1"
        }
    }
}

tasks.named("preBuild") {
    dependsOn(generateLlirModule)
}
