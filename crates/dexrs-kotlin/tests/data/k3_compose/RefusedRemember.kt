package k3.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember

@Composable
fun Defaulted(limit: Int = 10) {
    val l = remember(limit) { limit + 1 }
    Text("l$l")
}
