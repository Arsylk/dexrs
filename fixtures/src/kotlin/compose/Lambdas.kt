package fx.kotlin.compose

import androidx.compose.runtime.Composable

/**
 * Two composables of one file, each passing a composable lambda that captures nothing: the
 * file's singleton holder (ComposableSingletons$LambdasKt) holds both, one getter each.
 */
@Composable
fun Singletons() {
    Card("one") {
        Text("first singleton")
    }
    Other()
}

@Composable
fun Other() {
    Card("two") {
        Text("second singleton")
    }
}

/** An Activity-like class whose non-composable method passes a composable lambda. */
class Host {
    var content: (@Composable () -> Unit)? = null
        private set

    val contentSet: Boolean
        get() = content != null

    fun setContent(block: @Composable () -> Unit) {
        content = block
    }

    fun onCreate() {
        setContent {
            App(Theme("light", 2), listOf(Item(9, "nine")))
        }
    }
}
