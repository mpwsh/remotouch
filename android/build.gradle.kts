// Android Gradle Plugin. 8.13 is the last 8.x line and pairs with the
// Gradle 8.14 wrapper in gradle/wrapper; Android Studio's "AGP Upgrade
// Assistant" moves both together when a newer pair is wanted. The app's
// few classes are Java: no Kotlin plugin. (From baucord.)
plugins {
    id("com.android.application") version "8.13.0" apply false
}
