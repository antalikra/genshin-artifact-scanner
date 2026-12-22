plugins {
    id("com.android.application") version "8.7.3" apply false
    id("org.jetbrains.kotlin.android") version "2.0.21" apply false
}

// Keeps build output on a short path: Windows tools fail past 260 characters.
System.getenv("SCANNER_BUILD_DIR")?.let { dir ->
    allprojects { layout.buildDirectory = file("$dir/$name") }
}
