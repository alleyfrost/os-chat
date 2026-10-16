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
# PluginManager 扫 @Command 方法名（setKeepAlive / notifyMessage / saveToMedia / takePendingShare），
# Invoke.parseArgs 用 Jackson 按 @InvokeArg 的字段名绑（KeepAliveArgs.on、NotifyArgs.title/body、SaveToMediaArgs.src/name）。
# R8 一旦改名或裁掉，编译不报错、门不报错，症状是前台服务与通知在 release 装机上静默失效。
# 所以按注解保，不枚举类名——枚举会在加第三个插件那天漏掉一条。
-keep @app.tauri.annotation.TauriPlugin class * { *; }
-keepclassmembers @app.tauri.annotation.Command class * { *; }
-keepclassmembers class * { @app.tauri.annotation.InvokeArg *; }
# 前三条的**成立前提**：keep 规则按注解匹配，而 R8 默认会把注解属性从 dex 里抹掉；
# 抹掉之后运行时 `getAnnotations()` 拿不到 TauriPlugin/Command/InvokeArg，框架的扫描等于扫了个空集。
-keepattributes *Annotation*
