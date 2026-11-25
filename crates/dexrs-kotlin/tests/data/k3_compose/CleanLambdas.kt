package k3.compose

import androidx.compose.runtime.Composable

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

class Host {
    var content: (@Composable () -> Unit)? = null
        private set

    fun setContent(block: @Composable () -> Unit) {
        content = block
    }

    fun onCreate() {
        setContent {
            App(Theme("light", 2), listOf(Item(9, "nine")))
        }
    }
}
