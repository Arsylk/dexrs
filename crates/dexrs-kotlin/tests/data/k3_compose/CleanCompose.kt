package k3.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember

object Sink {
    val lines = mutableListOf<String>()

    fun emit(s: String) {
        lines.add(s)
    }
}

class Theme(val name: String, val size: Int) {
    fun scaled(f: Int): Int = size * f
}

data class Item(val id: Int, val label: String)

@Composable
fun Text(s: String) {
    Sink.emit(s)
}

@Composable
fun Label(text: String, size: Int = 12, prefix: String = text.take(1)) {
    Text("$prefix$text@$size")
}

@Composable
fun Labels() {
    Label("a")
    Label("b", 14)
    Label("c", prefix = "~")
}

@Composable
fun Remembers(seed: Int, name: String) {
    val plain = remember { mutableStateOf(0) }
    val keyed = remember(seed) { seed * 2 }
    val local = seed + 1
    val mixed = remember(name, local) { "$name$local" }
    Text("${plain.value} $keyed $mixed")
}

@Composable
fun Intrinsic(count: Int) {
    val doubled = remember(count) { count * 2 }
    Text("d$doubled")
}

@Composable
fun Mixed(p: Int) {
    val k = p * 3
    val v = remember(p, k) { p + k }
    Text("m$v")
}

@Composable
fun Conditional(show: Boolean, text: String) {
    if (show) {
        Text(text)
    } else {
        Label(text, 1)
    }
    Text("after")
}

@Composable
fun Early(items: List<Item>) {
    if (items.isEmpty()) {
        Text("none")
        return
    }
    Text("first ${items[0].label}")
}

@Composable
fun Keys(a: Int, b: String, c: Boolean) {
    key(a) { Text("k1 $a") }
    key(a, b) { Text("k2 $a$b") }
    key(a, b, c) { Text("k3 $a$b$c") }
}

@Composable
fun KeyedList(items: List<Item>) {
    for (item in items) {
        key(item.id) {
            Label(item.label)
        }
    }
}

@Composable
fun Twelve(
    p1: Int, p2: Int, p3: Int, p4: Int, p5: Int, p6: Int,
    p7: Int, p8: Int, p9: Int, p10: Int, p11: Int, p12: Int,
) {
    val r = remember(p12) { p12 * 100 }
    Text("${p1 + p2 + p3 + p4 + p5 + p6 + p7 + p8 + p9 + p10 + p11} $r")
}

@Composable
fun Int.Badge() {
    val b = remember(this) { this + 1000 }
    Text("badge $b")
}

class Screen(val title: String) {
    @Composable
    fun Header(level: Int) {
        val h = remember(level) { "h$level" }
        Text("$h $title")
    }

    @Composable
    fun String.Row(width: Int) {
        val w = remember(width) { width * 2 }
        Text("$this $w $title")
    }

    @Composable
    fun Body() {
        Header(1)
        "row".Row(3)
    }
}

@Composable
fun Card(title: String, content: @Composable () -> Unit) {
    Text("[$title")
    content()
    Text("]")
}

@Composable
fun Capturing(n: Int) {
    Card("cap") {
        Text("captured $n")
    }
}

@Composable
fun Each(items: List<Item>, row: @Composable (Item) -> Unit) {
    for (item in items) row(item)
}

@Composable
fun App(theme: Theme, items: List<Item>) {
    Labels()
    Remembers(1, theme.name)
    Intrinsic(theme.size)
    Mixed(2)
    Conditional(items.size > 1, "many")
    Early(items)
    Keys(1, "b", true)
    KeyedList(items)
    Twelve(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)
    7.Badge()
    Screen(theme.name).Body()
    Capturing(items.size)
    Each(items) { Text("each ${it.label}") }
    Singletons()
}
