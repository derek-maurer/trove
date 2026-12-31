# UniFFI Kotlin bindings use JNA for the native Rust library.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class uniffi.** { *; }
-keepclasseswithmembernames class * { native <methods>; }
