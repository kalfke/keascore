# kotlinx.serialization, OkHttp and WorkManager ship their own rules.
-keepattributes *Annotation*, InnerClasses
-keepclassmembers @kotlinx.serialization.Serializable class app.keascore.** {
    *** Companion;
    kotlinx.serialization.KSerializer serializer(...);
}
