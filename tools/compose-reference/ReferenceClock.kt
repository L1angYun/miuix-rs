// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(kotlinx.coroutines.InternalCoroutinesApi::class)

import java.util.PriorityQueue
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.resume
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Delay
import kotlinx.coroutines.DisposableHandle

// Frame timestamps drive animations. A second clock is needed for coroutine delay().
internal class ReferenceClock : CoroutineDispatcher(), Delay {
    private class Alarm(val at: Long, val order: Long, val run: Runnable)
    private val alarms = PriorityQueue(compareBy<Alarm> { it.at }.thenBy { it.order })
    private var sequence = 0L
    var millis = 0L
        private set

    override fun isDispatchNeeded(context: CoroutineContext) = false
    override fun dispatch(context: CoroutineContext, block: Runnable) {
        alarms.add(Alarm(millis, sequence++, block))
    }

    private fun schedule(wait: Long, task: Runnable): DisposableHandle {
        val alarm = Alarm(millis + wait.coerceIn(0, Long.MAX_VALUE - millis), sequence++, task)
        alarms.add(alarm)
        return DisposableHandle { alarms.remove(alarm) }
    }
    override fun scheduleResumeAfterDelay(timeMillis: Long, continuation: CancellableContinuation<Unit>) {
        val handle = schedule(timeMillis) { if (continuation.isActive) continuation.resume(Unit) }
        continuation.invokeOnCancellation { handle.dispose() }
    }
    override fun invokeOnTimeout(timeMillis: Long, block: Runnable, context: CoroutineContext) =
        schedule(timeMillis, block)

    fun advance(target: Long) {
        require(target >= millis)
        while (alarms.isNotEmpty() && alarms.peek().at <= target) {
            val next = alarms.remove()
            millis = next.at
            next.run.run()
        }
        millis = target
    }
}

internal fun nanos(frame: Int) = (frame * 1_000_000_000L + 30L) / 60L
