// SPDX-License-Identifier: GPL-3.0-only
dependencies {
    add("desktopMainImplementation", "org.jetbrains.skiko:skiko-awt-runtime-windows-x64:0.156.1")
}
val captureClasspath = configurations.named("desktopRuntimeClasspath")
val captureJar = tasks.named("desktopJar")
tasks.register("referenceRuntime") {
    dependsOn(captureJar, captureClasspath)
    doLast {
        val appJar = captureJar.get().outputs.files.singleFile
        // Use the desktop example's aboutlibraries.json via its real classpath loader.
        val resources = file("../desktop/src/desktopMain/resources")
        val cp = (files(appJar, resources) + captureClasspath.get()).asPath
        file("reference.args").writeText(
            "-Djava.awt.headless=true\n--enable-native-access=ALL-UNNAMED\n-cp\n\"" +
                cp.replace('\\', '/') + "\"\nDesktopReferenceKt\n",
        )
        // Only the gesture JVM uses the virtual timeout dispatcher.
        val root = file("build/reference-dispatcher")
        val service = root.resolve("META-INF/services/kotlinx.coroutines.internal.MainDispatcherFactory")
        service.parentFile.mkdirs()
        service.writeText("ProbeMainFactory\n")
        val gestureClasspath = root.absolutePath + File.pathSeparator + cp
        file("gestures.args").writeText(
            "-Djava.awt.headless=true\n-Dkotlinx.coroutines.main.delay=true\n" +
                "--enable-native-access=ALL-UNNAMED\n-cp\n\"" +
                gestureClasspath.replace('\\', '/') + "\"\nGestureProbeKt\n",
        )
    }
}
