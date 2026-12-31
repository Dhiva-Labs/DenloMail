# Called from Rust by name, and calling into it.
-keep class com.dhivalabs.denlomail.MainActivity { public *; native <methods>; }
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
