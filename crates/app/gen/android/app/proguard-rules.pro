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
# Invoke.parseArgs 用 Jackson 按 @InvokeArg 载荷类的字段名绑（KeepAliveArgs.on、NotifyArgs.title/body、SaveToMediaArgs.src/name）。
# R8 一旦改名或裁掉，编译不报错、门不报错，症状是前台服务与通知在 release 装机上静默失效。
# 所以按注解保，不枚举类名——枚举会在加第三个插件那天漏掉一条。
#
# 注解在 keep 规则里**写在哪一位**决定它筛什么：写在 `class` 之前筛**类注解**，写在成员类型之前筛**成员注解**。
# 放错位的规则不报错，只是静默匹配空集——本档第一版就是把 @InvokeArg（@Target 只有 CLASS，
# tauri-2.12.3 mobile/android/.../annotation/InvokeArg.kt:8）写在成员位、把 @Command（挂在方法上）写在 class 位，
# 两条都是死规则，而 `@Keep` 只在 SaveToMediaArgs 上，于是 on/title/body 三个键其实没人保。按下面这个形状才是对的：
#
# 1) 插件类本身 + 它的全部成员（@Command 的方法名由这一条保住）。TauriPlugin 无 @Target、挂在类上。
-keep @app.tauri.annotation.TauriPlugin class * { *; }
# 2) @InvokeArg 的载荷类 + 全部成员——Jackson 读的是字段/getter 的名字，改名即静默降级。
#    用 -keep 而不是 -keepclassmembers：后者的成员只在「类已被保住」时才保住，而今天只有 SaveToMediaArgs
#    靠类上的 @Keep 蹭到那条（androidx 自带的 -keep @androidx.annotation.Keep class * {*;}），
#    KeepAliveArgs / NotifyArgs 并没有别的保类规则，不该把它们的存续押在「class 字面量恰好可直达」上。
-keep @app.tauri.annotation.InvokeArg class * { *; }
# 3) 成员位的 @Command 显式保一遍方法名。今天它是冗余的（规则 1 已经保了插件类的全部成员），
#    留着是为了「命令方法不在 @TauriPlugin 类里」那天还成立，并且让上面那句注释有一条对得上的规则。
#    这一发的形状抄 androidx 自己随包带的那份（annotation-jvm 的 META-INF/proguard/androidx-annotations.pro:4-6
#    就是 -keepclasseswithmembers class * { @androidx.annotation.Keep <methods>; }），所以语法成立不是赌的。
-keepclasseswithmembers class * { @app.tauri.annotation.Command <methods>; }
# 4) 运行时反射读注解（框架的 PluginManager 用 getAnnotations()/isAnnotationPresent）要求注解留在 dex 里；
#    这条与上面三条是「静态匹配」与「运行时可见」两回事，缺了它前三条在收缩期照样生效、装机后框架扫不到。
#    诚实登记：AGP 9.3.1 的默认 proguard 配置里是否**已经**带同名规则，今天没有读数（release 还没构建过），
#    所以这条按双保险留着——Task 13 首次 release 构建时把 default_proguard_files 里那份 keepattributes 抄进 m3-acceptance。
-keepattributes *Annotation*
