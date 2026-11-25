package k3.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.key

@Composable
fun KeyReturn(items: List<Item>, stop: Int) {
    for (item in items) {
        key(item.id) {
            if (item.id == stop) return
            Text(item.label)
        }
    }
    Text("all")
}
