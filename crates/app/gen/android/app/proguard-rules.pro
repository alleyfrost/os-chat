# Add project specific ProGuard rules here.
# You can control the set of applied configuration files using the
# proguardFiles setting in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# If your project uses WebView with JS, uncomment the following
# and specify the fully qualified class name to the JavaScript interface
# class:
#-keepclassmembers class fqcn.of.javascript.interface.for.webview {
#   public *;
#}

# Uncomment this to preserve the line number information for
# debugging stack traces.
#-keepattributes SourceFile,LineNumberTable

# If you keep the line number information, uncomment this to
# hide the original source file name.
#-renamesourcefileattribute SourceFile

# M3c（spec §6.4）：Rust→Kotlin 的插件派发面全靠反射按名字找——
# PluginHandle.kt:38 用 getAnnotation(TauriPlugin::class)、:163-173 用 isAnnotationPresent(Command::class) 逐个方法筛
# （PluginManager.kt 自己零次注解读取），Invoke.parseArgs 则用 Jackson 按 @InvokeArg 载荷类的字段名绑
# （KeepAliveArgs.on、NotifyArgs.title/body、SaveToMediaArgs.src/name）。
# R8 一旦改名或裁掉，编译不报错、门不报错，症状是前台服务与通知在 release 装机上静默失效。
# 所以按注解保，不枚举类名——枚举会在加第三个插件那天漏掉一条。
#
# 注解在 keep 规则里**写在哪一位**决定它筛什么：写在 `class` 之前筛**类注解**，写在成员类型之前筛**成员注解**。
# 放错位的规则不报错，只是静默匹配空集——本档第一版就错了两位：@InvokeArg 只能挂类（InvokeArg.kt:8 的
# @Target(AnnotationTarget.CLASS)）却被写在成员位，@Command 挂在方法上（PluginMethod.kt:8 声明的
# annotation class Command 无 @Target）却被写在 class 位。2026-10-16 用 SDK 自带的 r8.jar 喂 app+tauri 两份真实
# class 输入复量：错位的两条各自报 `Proguard configuration rule does not match anything`，下面这三条一条都不报。
#
# 框架自己带了一份规则（tauri-2.12.3/mobile/android/consumer-rules.pro:19-25 保 @TauriPlugin 类的 @Command 方法、
# :27-29 保 @InvokeArg 类的全部成员，经同目录 build.gradle.kts:16 的 consumerProguardFiles 挂上）。它是否真的进到
# app 这一侧的 R8 配置**今天没有读数**：:tauri-android 是 tauri.settings.gradle 里的**源码 project 依赖**，
# AGP 对源码依赖是否传播 consumer 规则未验。下面这几条不押在那份文件上——它在仓外的 cargo registry 里，
# 版本一动就变，而这一格要的是自己看得见、且 R8 亲口说匹配得上的保证。
#
# 1) 插件类本身 + 它的全部成员（本档两个插件的 @Command 方法名由这一条保住）。
-keep @app.tauri.annotation.TauriPlugin class * { *; }
# 2) @InvokeArg 的载荷类 + 全部成员。载荷类由 Jackson 反射实例化，没有静态可达的 new，所以用 -keep
#    连类本身一起保住；-keepclassmembers 只在类已被别处保住时才起作用，对它们是空转。
-keep @app.tauri.annotation.InvokeArg class * { *; }
# 3) 这一条**承重**，不是冗余：规则 1 只覆盖带 @TauriPlugin 的类，而框架基类 app.tauri.plugin.Plugin
#    （Plugin.kt:45，没有 @TauriPlugin）自己挂了 4 个 @Command——registerListener/removeListener/
#    checkPermissions/requestPermissions（:233/:247/:267/:292），同样走反射派发。同一次 A/B 读数：
#    去掉本条 mapping 出 `app.tauri.plugin.Plugin -> app.tauri.plugin.e`，留着出 `-> app.tauri.plugin.Plugin`。
#    形状抄 androidx 随包带的那份（annotation-jvm-1.9.1 的 META-INF/proguard/androidx-annotations.pro:4-6）。
-keepclasseswithmembers class * { @app.tauri.annotation.Command <methods>; }
# 4) 上面三条管**收缩期怎么匹配**，这一条管**运行时反射能不能在 dex 里读到注解**，两回事：
#    缺了它前三条在收缩期照样生效，装机后 PluginHandle 的 getAnnotation/isAnnotationPresent 却扫到空集。
#    AGP 9.3.1 的默认配置里是否已经带同名规则，今天同样没有读数（release 还没构建过），按双保险留着——
#    Task 13 首次 release 构建时和上面那段一起取证：读 mapping/universalRelease/configuration.txt。
-keepattributes *Annotation*
