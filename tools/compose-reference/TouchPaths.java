// SPDX-License-Identifier: GPL-3.0-only
// JDK 21 source launcher. Drive the prepared Kotlin Probe, including its
// private value-class touch function. Never alter the shared Kotlin jar.
import androidx.compose.ui.ImageComposeScene;
import androidx.compose.ui.input.pointer.PointerEventType;
import java.io.File;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import kotlin.Unit;
import kotlin.jvm.functions.Function1;

public final class TouchPaths {
    private record Sample(int type, int travel) {}

    private static int event(String kind) throws ReflectiveOperationException {
        Object companion = PointerEventType.Companion;
        for (Method getter : companion.getClass().getMethods()) {
            if (getter.getName().startsWith("get" + kind + "-") && getter.getParameterCount() == 0)
                return (int) getter.invoke(companion);
        }
        throw new IllegalArgumentException(kind);
    }

    // The source launcher and the package-private Probe have different
    // class loaders. Look up the API by shape, not a compiler-generated suffix.
    private static <T extends AccessibleObject> T visible(T item) {
        item.setAccessible(true);
        return item;
    }

    private static void record(Path root, String[] c, List<String> lines) throws Exception {
        Class<?> probe = Class.forName("Probe");
        Method touch = visible(Arrays.stream(GestureProbeKt.class.getDeclaredMethods())
            .filter(m -> m.getName().startsWith("touch-") &&
                Arrays.equals(m.getParameterTypes(), new Class<?>[]{probe, int.class, long.class}))
            .findFirst().orElseThrow());
        Method render = visible(probe.getDeclaredMethod("render", String.class, Function1.class));
        Method getScene = visible(probe.getDeclaredMethod("getScene"));
        Method getTrace = visible(probe.getDeclaredMethod("getTrace"));
        Map<Integer, Sample> events = new HashMap<>();
        for (String line : lines) {
            String[] e = line.split("\t");
            if (c[0].equals(e[0]))
                events.put(Integer.parseInt(e[1]), new Sample(event(e[2]), Integer.parseInt(e[3])));
        }
        int last = 4 + Integer.parseInt(c[3]);
        int release = last + 1 + Integer.parseInt(c[4]);
        int end = release + Integer.parseInt(c[5]);
        Path out = Files.createDirectories(root.resolve(c[0]).resolve("compose"));
        StringBuilder rows = new StringBuilder("scene\tframe\tpage\tposition\tbodyTopPx\n");
        Object p = visible(probe.getDeclaredConstructor(File.class, int.class, int.class, float.class,
            String.class, String.class, String.class, Appendable.class, File.class))
            .newInstance(out.toFile(), 720, 1563, 1.75f, c[1], c[2], "scroll", rows, null);
        try {
            for (int i = 0; i <= end; i++) {
                Sample s = events.get(i);
                String stage = i == 3 ? "idle" : i == last ? "lastmove" :
                    i == release ? "release" : i == end ? "end" : null;
                Function1<Object, Unit> input = ignored -> {
                    if (s != null) {
                        float y = 1563 * .45f - s.travel();
                        long xy = ((long) Float.floatToRawIntBits(360f) << 32)
                            | Integer.toUnsignedLong(Float.floatToRawIntBits(y));
                        try {
                            touch.invoke(null, p, s.type(), xy);
                        } catch (ReflectiveOperationException ex) {
                            throw new IllegalStateException(ex);
                        }
                    }
                    return Unit.INSTANCE;
                };
                render.invoke(p, stage, input);
            }
            Files.writeString(out.resolve("trace.tsv"), getTrace.invoke(p).toString());
            Files.writeString(out.resolve("timeline.tsv"), rows);
        } finally {
            ((ImageComposeScene) getScene.invoke(p)).close();
        }
    }

    public static void main(String[] args) throws Exception {
        Path root = Path.of(args[0]);
        List<String> events = Files.readAllLines(Path.of(args[1]));
        GestureProbeKt.main(new String[]{args[0], "720", "1563", "1.75", "light", "glass", "timer"});
        for (String line : Files.readAllLines(root.resolve("cases.tsv"))) {
            GestureProbeKt.onSceneThread(() -> {
                try {
                    record(root, line.split("\t"), events);
                } catch (Exception ex) {
                    throw new IllegalStateException(line, ex);
                }
                return Unit.INSTANCE;
            });
        }
    }
}
