// SPDX-License-Identifier: GPL-3.0-only
// Wheel-only diagnostic. The Python launcher gives each order and terminal frame a fresh JVM.
import androidx.compose.foundation.lazy.LazyListState;
import androidx.compose.runtime.snapshots.Snapshot;
import androidx.compose.ui.ImageComposeScene;
import androidx.compose.ui.input.pointer.PointerEventType;
import androidx.compose.ui.layout.LayoutInfo;
import androidx.compose.ui.platform.WindowInfo;
import androidx.compose.ui.scene.ComposeScene;
import androidx.compose.ui.semantics.SemanticsNode;
import androidx.compose.ui.semantics.SemanticsProperties;
import java.io.File;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import kotlin.Unit;
import kotlin.jvm.functions.Function1;
import top.yukonga.miuix.kmp.basic.ScrollBehavior;
import top.yukonga.miuix.kmp.basic.TopAppBarState;

public final class WheelBoundary {
    static final String HEADER = "scene\tframe\tpage\tposition\tbodyTopPx\n";

    static Object newProbe(Path out, String name, Appendable timeline) throws ReflectiveOperationException {
        var parts = name.split("-");
        return open(Class.forName("Probe").getDeclaredConstructor(File.class, int.class, int.class,
            float.class, String.class, String.class, String.class, Appendable.class, File.class))
            .newInstance(out.toFile(), 720, 1563, 1.75f, parts[0], parts[1], "scroll", timeline, null);
    }

    // In control runs Kotlin owns every event, inspection, capture and scene disposal.
    // Do not install the diagnostic readers here, even for the last frame.
    static void original(Path dir, List<String> names) throws Exception {
        try (var timeline = Files.newBufferedWriter(dir.resolve("timeline.tsv"))) {
            timeline.write(HEADER);
            for (String name : names) GestureProbeKt.onSceneThread(() -> {
                try {
                    var probe = newProbe(dir, name, timeline);
                    open(probe.getClass().getDeclaredMethod("run")).invoke(probe);
                } catch (ReflectiveOperationException e) {
                    throw new IllegalStateException(name, e);
                }
                return Unit.INSTANCE;
            });
        }
    }

    static <T extends AccessibleObject> T open(T value) { value.setAccessible(true); return value; }
    static int event(String kind) throws Exception {
        var companion = PointerEventType.Companion;
        for (Method m : companion.getClass().getMethods())
            if (m.getName().startsWith("get"+kind+"-") && m.getParameterCount()==0)
                return (int)m.invoke(companion);
        throw new NoSuchMethodException(kind);
    }
    static long xy(float x, float y) {
        return ((long)Float.floatToRawIntBits(x)<<32) | Integer.toUnsignedLong(Float.floatToRawIntBits(y));
    }
    static Object field(Object o, String name) throws ReflectiveOperationException {
        return open(o.getClass().getDeclaredField(name)).get(o);
    }
    // PageUtils.pageScrollModifiers installs this exact nested scroll connection on the Home list.
    // Bind once, outside event dispatch. Never invoke a nested-scroll hook ourselves.
    static final class Model {
        TopAppBarState top;
        LazyListState list;
        final StringBuilder log = new StringBuilder(
            "frame\tphase\tms\theightOffset\tlimit\tcontentOffset\tfirstIndex\tfirstOffset\tbeforePadding\n");
        void bind(LayoutInfo heading) throws ReflectiveOperationException {
            for (var l=heading; l!=null; l=l.getParentInfo()) {
                for (var info:l.getModifierInfo()) {
                    var m=info.getModifier();
                    switch(m.getClass().getName()) {
                    case "androidx.compose.ui.input.nestedscroll.NestedScrollElement" -> {
                        var c=field(m,"connection");
                        if (c.getClass().getName().equals(
                            "top.yukonga.miuix.kmp.basic.ExitUntilCollapsedScrollBehavior$nestedScrollConnection$1"))
                            top=((ScrollBehavior)field(c,"this$0")).getState();
                    }
                    case "androidx.compose.foundation.lazy.LazyListState$remeasurementModifier$1" ->
                        list=(LazyListState)field(m,"this$0");
                    case "androidx.compose.foundation.lazy.layout.LazyLayoutSemanticsModifier" -> {
                        var semantics=field(m,"state");
                        if (semantics.getClass().getName().equals(
                            "androidx.compose.foundation.lazy.LazyLayoutSemanticStateKt$LazyLayoutSemanticState$1"))
                            list=(LazyListState)field(semantics,"$state");
                    }
                    }
                }
                if (top!=null && list!=null) return;
            }
            throw new IllegalStateException("Home modifiers missing: top="+(top!=null)+", list="+(list!=null));
        }
        void sample(int f, String phase, ReferenceClock clock) {
            log.append(f+"\t"+phase+"\t"+clock.getMillis()+"\t"+top.getHeightOffset()+"\t"
                +top.getHeightOffsetLimit()+"\t"+top.getContentOffset()+"\t"+list.getFirstVisibleItemIndex()
                +"\t"+list.getFirstVisibleItemScrollOffset()+"\t"+list.getLayoutInfo().getBeforeContentPadding()+"\n");
        }
    }
    static class View {
        float title = Float.NaN, body = Float.NaN, search = Float.NaN, scale, font;
        int focused;
        LayoutInfo heading, home;
        final List<SemanticsNode> axes = new ArrayList<>();
        void visit(SemanticsNode n) {
            var c = n.getConfig();
            var p = SemanticsProperties.INSTANCE;
            if (Boolean.TRUE.equals(c.getOrElseNullable(p.getFocused(), () -> null))) focused++;
            if (c.getOrElseNullable(p.getVerticalScrollAxisRange(), () -> null) != null) axes.add(n);
            var text = c.getOrElseNullable(p.getText(), () -> null);
            if (text != null && !text.isEmpty()) {
                var b = n.getBoundsInRoot();
                var label = text.get(0).getText();
                if (label.equals("Home") && b.getTop()<200 && b.getHeight()>60) {
                    title=b.getTop();
                    home=n.getLayoutInfo();
                }
                if (label.equals("SearchBar")) search=b.getTop();
                if (label.equals("Basic Component")) {
                    heading=n.getLayoutInfo();
                    scale=heading.getDensity().getDensity();
                    font=heading.getDensity().getFontScale();
                    body=b.getTop();
                }
            }
            for (var child:n.getChildren()) visit(child);
        }
        // The top and body are separate children of the same Scaffold. Don't assume equal depths.
        int branchHeight(LayoutInfo list) {
            for (var titleChild=home; titleChild!=null; titleChild=titleChild.getParentInfo()) {
                for (var l=list; l!=null; l=l.getParentInfo())
                    if (titleChild!=l && titleChild.getParentInfo()!=null &&
                        titleChild.getParentInfo()==l.getParentInfo()) return titleChild.getHeight();
            }
            return -1;
        }
        String layout() {
            for (var l=heading; l!=null; l=l.getParentInfo())
                for (var n:axes) if (n.getLayoutInfo()==l) {
                    var axis=n.getConfig().getOrElseNullable(
                        SemanticsProperties.INSTANCE.getVerticalScrollAxisRange(), () -> null).getValue().invoke();
                    return axis+"\t"+branchHeight(l);
                }
            throw new IllegalStateException("No vertical list ancestor");
        }
    }
    static void record(Path root, String name, int stop) throws Exception {
        Path out=Files.createDirectory(root.resolve(name));
        Class<?> p=Class.forName("Probe");
        Method render=open(p.getDeclaredMethod("render", String.class, Function1.class));
        Method send=open(Arrays.stream(p.getDeclaredMethods()).filter(m ->
            m.getName().startsWith("event-") && Arrays.equals(m.getParameterTypes(),
                new Class<?>[]{int.class,long.class,long.class})).findFirst().orElseThrow());
        var timeline=new StringBuilder(HEADER);
        var model=new Model();
        var stats=new StringBuilder("frame\tphase\tms\tfocus\tfocusedNodes\tdensity\tfont\tpending\ttitleY\tbodyY\tsearchY\taxis\tbarHeight\n");
        var probe=newProbe(out, name, timeline);
        var image=(ImageComposeScene)open(p.getDeclaredMethod("getScene")).invoke(probe);
        try {
            var scene=(ComposeScene)open(ImageComposeScene.class.getDeclaredField("scene")).get(image);
            var window=(WindowInfo)open(ImageComposeScene.class.getDeclaredField("_windowInfo")).get(image);
            var clock=(ReferenceClock)open(p.getDeclaredMethod("getClock")).invoke(probe);
            int move=event("Move"), wheel=event("Scroll");
            long at=xy(720*.6f,1563*.5f);
            for (int f=0; f<=stop; f++) {
                final int i=f;
                Function1<Object,Unit> input=ignored -> {
                    try {
                        if (i==4) send.invoke(probe,move,at,xy(0,0));
                        if (i==4 || i==65) {
                            model.sample(i,"beforeScroll",clock);
                            send.invoke(probe,wheel,at,xy(0,i==4?3:-3));
                            model.sample(i,"afterScroll",clock);
                        }
                    } catch (Exception e) {throw new IllegalStateException(e);}
                    return Unit.INSTANCE;
                };
                String stage=switch(f) {
                    case 3 -> "idle"; case 4 -> "wheel"; case 9 -> "early";
                    case 16 -> "middle"; case 64 -> "settled"; default -> null;
                };
                render.invoke(probe,stage,input);
                if (f<3 || (f>6 && f<64)) continue;
                // Intervene only after the terminal render. Never reuse that scene for another frame.
                for (String phase:List.of("rendered","reread","notify","measure")) {
                    if (phase.equals("notify")) Snapshot.Companion.sendApplyNotifications();
                    if (phase.equals("measure")) scene.measureAndLayout();
                    if (clock.getMillis()!=ReferenceClockKt.nanos(f)/1000000L)
                        throw new IllegalStateException("Clock advanced");
                    boolean pending=scene.getHasPendingMeasureOrLayout();
                    if (f>3) model.sample(f,phase,clock);
                    var v=new View();
                    for (var owner:image.getSemanticsOwners()) v.visit(owner.getUnmergedRootSemanticsNode());
                    if (!Float.isFinite(v.title+v.body+v.search)) throw new IllegalStateException("Missing anchors");
                    if (f==3) {
                        model.bind(v.heading);
                        model.sample(f,phase,clock);
                    }
                    stats.append(f+"\t"+phase+"\t"+clock.getMillis()+"\t"+window.isWindowFocused()+"\t"
                        +v.focused+"\t"+v.scale+"\t"+v.font+"\t"+pending+"\t"+v.title+"\t"
                        +v.body+"\t"+v.search+"\t"+v.layout()+"\n");
                    if (f!=stop) break;
                }
            }
            Files.writeString(out.resolve("timeline.tsv"),timeline);
            Files.writeString(out.resolve("boundary.tsv"),stats);
            Files.writeString(out.resolve("model.tsv"),model.log);
            Files.writeString(out.resolve("trace.tsv"),open(p.getDeclaredMethod("getTrace")).invoke(probe).toString());
        } finally {image.close();}
    }
    public static void main(String[] args) throws Exception {
        if (args.length != 3 || !List.of("raw", "5", "6", "70", "71").contains(args[1])
            || !List.of("forward", "reverse").contains(args[2]))
            throw new IllegalArgumentException("NEW_DIR raw|5|6|70|71 forward|reverse");
        var dir = Files.createDirectory(Path.of(args[0]));
        GestureProbeKt.main(new String[]{dir.toString(), "720", "1563", "1.75", "light", "glass", "timer"});
        var names = new ArrayList<>(List.of("light-glass", "light-original", "light-docked",
            "dark-glass", "dark-original", "dark-docked"));
        if (args[2].equals("reverse")) Collections.reverse(names);
        if (args[1].equals("raw")) {
            original(dir, names);
        } else {
            int stop = Integer.parseInt(args[1]);
            for (String name : names) GestureProbeKt.onSceneThread(() -> {
                try {
                    record(dir, name, stop);
                } catch (Exception e) {
                    throw new IllegalStateException(name, e);
                }
                return Unit.INSTANCE;
            });
        }
        Files.write(dir.resolve("order.txt"), names);
    }
}
