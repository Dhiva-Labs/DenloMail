# Called from Rust by name, and calling into it.
-keep class com.dhivalabs.lightmail.MainActivity { public *; native <methods>; }
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
