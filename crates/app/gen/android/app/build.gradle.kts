import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// M3c（spec §2.3）：release 签名配置。文件不在仓里也不该在（app/.gitignore 第七条）。
// 缺失时**不抛异常**——抛了就把 debug 那条路一起堵死（gradle 配置期任何一抛，所有变体一起红）。
// 只打一条 error：release 门会在跑之前单独钉「文件必须存在」，红话由那道门给人话。
val releaseKeystore = Properties().apply {
    val propFile = file("keystore.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// 取值允许 env:VARNAME 形态（口令不进文件、不进 argv 的唯一办法）。providers 是 configuration-cache
// 认可的环境变量读法；直接 System.getenv 留作 Step 5 报 problem 时的退路（同文件 :10-15 那格同理）。
fun ksValue(key: String): String? {
    val raw = releaseKeystore.getProperty(key) ?: return null
    if (!raw.startsWith("env:")) return raw
    return providers.environmentVariable(raw.removePrefix("env:")).orNull
}

val ksReady = ksValue("storeFile")?.isNotBlank() == true

android {
    compileSdk = 37
    namespace = "com.oschat.app"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "com.oschat.app"
        minSdk = 24
        targetSdk = 37
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    signingConfigs {
        if (ksReady) {
            create("release") {
                // 配置期求值：signingConfig 的字段就是配置期的值，不是 Provider。
                storeFile = file(ksValue("storeFile")!!)
                storePassword = ksValue("storePassword")
                keyAlias = ksValue("keyAlias")
                keyPassword = ksValue("keyPassword")
            }
        } else {
            logger.error(
                "release 签名配置缺失：keystore.properties 不存在或 OSCHAT_KEYSTORE_FILE/OSCHAT_KEYSTORE_PW 为空。" +
                    "debug 产物不受影响；scripts/m3/android_apk_release.sh 会在自己那一步红。"
            )
        }
    }
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            optimization {
               enable = true
            }
            if (ksReady) signingConfig = signingConfigs.getByName("release")
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    // 扫码加入（CameraX 预览 + ZXing 解码；华为无 GMS 也可用，不依赖 Google Play Services）
    implementation("androidx.camera:camera-core:1.4.2")
    implementation("androidx.camera:camera-camera2:1.4.2")
    implementation("androidx.camera:camera-lifecycle:1.4.2")
    implementation("androidx.camera:camera-view:1.4.2")
    implementation("com.google.zxing:core:3.5.3")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))
