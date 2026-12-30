// SPDX-License-Identifier: GPL-3.0-only
// Appended to GestureProbe.kt only in the dedicated wheel build. The scene,
// coroutine clock, semantic traversal and rendering stay in the original Probe.
object WheelClock {
    private data class Step(val ns: Long, val stage: String, val dy: Int)
    private lateinit var steps: List<Step>
    private val used = StringBuilder()
    private var next = 0

    fun nanos(frame: Int): Long {
        check(frame == next++)
        return steps[frame].ns.also { used.appendLine(it) }
    }

    @JvmStatic
    fun main(args: Array<String>) {
        val out = File(args.single())
        steps = out.resolve("clock.tsv").readLines().map { line ->
            val (ns, stage, dy) = line.split('\t')
            require(stage in setOf("-", "idle", "wheel", "early", "middle", "settled", "restored"))
            Step(ns.toLong(), stage, dy.toInt())
        }
        require(steps.size in 4..3601 && steps.first().ns == 0L)
        require(steps.zipWithNext().all { (a, b) -> a.ns < b.ns })
        require(steps.map { it.dy }.filter { it != 0 } == listOf(3, -3))
        onSceneThread { checkTimer(out) }
        onSceneThread {
            val rows = StringBuilder("scene\tframe\tpage\tposition\tbodyTopPx\n")
            val returned = StringBuilder("frame\tns\tmillis\tstage\n")
            val probe = Probe(out, 720, 1563, 1.75f, "light", "glass", "scroll", rows, null)
            try {
                val at = Offset(probe.width * .6f, probe.height * .5f)
                steps.forEachIndexed { i, step ->
                    probe.render(step.stage.takeUnless { it == "-" }) {
                        if (step.dy > 0) event(Event.Move, at)
                        if (step.dy != 0) event(Event.Scroll, at, Offset(0f, step.dy.toFloat()))
                    }
                    // Only acknowledge a frame after render(), inspect() and frame++ return.
                    check(probe.frame == i + 1 && next == probe.frame)
                    check(probe.clock.millis == step.ns / 1_000_000L)
                    returned.appendLine(listOf(i, step.ns, probe.clock.millis, step.stage).joinToString("\t"))
                }
                out.resolve("scene.txt").writeText(probe.prefix + "\n")
                out.resolve(probe.prefix + ".tsv").writeText(probe.trace.toString())
                out.resolve("timeline.tsv").writeText(rows.toString())
                out.resolve("ns.txt").writeText(used.toString())
                out.resolve("returned.tsv").writeText(returned.toString())
            } finally {
                probe.scene.close()
            }
        }
    }
}
