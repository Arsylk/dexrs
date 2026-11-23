package fx.kotlin.compose

import androidx.compose.runtime.AbstractApplier
import androidx.compose.runtime.Composition
import androidx.compose.runtime.Recomposer
import kotlin.coroutines.EmptyCoroutineContext

/** An applier for compositions that emit no nodes: the composables here only write to Sink. */
class NoNodes : AbstractApplier<Unit>(Unit) {
    override fun insertTopDown(index: Int, instance: Unit) {}

    override fun insertBottomUp(index: Int, instance: Unit) {}

    override fun remove(index: Int, count: Int) {}

    override fun move(from: Int, to: Int, count: Int) {}

    override fun onClear() {}
}

/**
 * Composes App once and returns what it emitted. This is the entry point that makes the
 * runtime's Composer implementation reachable, so that R8 keeps the composables' bodies in the
 * .r8o and .r8s variants (without it R8 proves the Composer interface has no instance and
 * replaces every composable body with a throw). The runtime is the Android build, whose
 * snapshot system needs android.os.Looper, so main does not call it on the JVM.
 */
fun compose(): List<String> {
    val recomposer = Recomposer(EmptyCoroutineContext)
    val composition = Composition(NoNodes(), recomposer)
    composition.setContent { App(Theme("t", 3), listOf(Item(1, "one"), Item(2, "two"))) }
    composition.dispose()
    recomposer.cancel()
    return Sink.lines.toList()
}
