package fx.kotlin.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember

/** What the composables below render into; a plain object, never read by the runtime. */
object Sink {
    val lines = mutableListOf<String>()

    fun emit(s: String) {
        lines.add(s)
    }
}

/** A public class without composables: the plugin adds its $stable field. */
class Theme(val name: String, val size: Int) {
    fun scaled(f: Int): Int = size * f
}

/** A public data class used as a composable parameter. */
data class Item(val id: Int, val label: String)

/** The leaf composable the others call. */
@Composable
fun Text(s: String) {
    Sink.emit(s)
}

/** A composable with defaults, one constant and one computed. */
@Composable
fun Label(text: String, size: Int = 12, prefix: String = text.take(1)) {
    Text("$prefix$text@$size")
}

/** A call that omits a defaulted argument, and one that passes it. */
@Composable
fun Labels() {
    Label("a")
    Label("b", 14)
    Label("c", prefix = "~")
}

/** remember with no key, an explicit key and two keys. */
@Composable
fun Remembers(seed: Int, name: String) {
    val plain = remember { mutableStateOf(0) }
    val keyed = remember(seed) { seed * 2 }
    val local = seed + 1
    val mixed = remember(name, local) { "$name$local" }
    Text("${plain.value} $keyed $mixed")
}

/** remember keyed on a stable parameter only: the plugin's intrinsic form with $changed. */
@Composable
fun Intrinsic(count: Int) {
    val doubled = remember(count) { count * 2 }
    Text("d$doubled")
}

/** remember(p) with p a defaulted parameter. */
@Composable
fun Defaulted(limit: Int = 10) {
    val l = remember(limit) { limit + 1 }
    Text("l$l")
}

/** remember(p, k) mixing a stable parameter and a local. */
@Composable
fun Mixed(p: Int) {
    val k = p * 3
    val v = remember(p, k) { p + k }
    Text("m$v")
}

/** A conditional composable call, bracketed by replace groups. */
@Composable
fun Conditional(show: Boolean, text: String) {
    if (show) {
        Text(text)
    } else {
        Label(text, 1)
    }
    Text("after")
}

/** An early return: the restart tail is repeated with its own lambda. */
@Composable
fun Early(items: List<Item>) {
    if (items.isEmpty()) {
        Text("none")
        return
    }
    Text("first ${items[0].label}")
}

/** key with an Int key, with two keys and with three. */
@Composable
fun Keys(a: Int, b: String, c: Boolean) {
    key(a) { Text("k1 $a") }
    key(a, b) { Text("k2 $a$b") }
    key(a, b, c) { Text("k3 $a$b$c") }
}

/** A key block inside a for loop: a movable group per item. */
@Composable
fun KeyedList(items: List<Item>) {
    for (item in items) {
        key(item.id) {
            Label(item.label)
        }
    }
}

/** A key block that returns from the composable. */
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

/** A composable with twelve parameters: the twelfth lives in $changed1. */
@Composable
fun Twelve(
    p1: Int, p2: Int, p3: Int, p4: Int, p5: Int, p6: Int,
    p7: Int, p8: Int, p9: Int, p10: Int, p11: Int, p12: Int,
) {
    val r = remember(p12) { p12 * 100 }
    Text("${p1 + p2 + p3 + p4 + p5 + p6 + p7 + p8 + p9 + p10 + p11} $r")
}

/** Intrinsic remember on the receiver of an extension composable. */
@Composable
fun Int.Badge() {
    val b = remember(this) { this + 1000 }
    Text("badge $b")
}

/** A class with a member composable and a member extension composable. */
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

/** A composable taking a composable lambda, and one passing a lambda that captures. */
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

/** A composable lambda with a parameter, invoked with the Composer and a mask. */
@Composable
fun Each(items: List<Item>, row: @Composable (Item) -> Unit) {
    for (item in items) row(item)
}

@Composable
fun App(theme: Theme, items: List<Item>) {
    Labels()
    Remembers(1, theme.name)
    Intrinsic(theme.size)
    Defaulted()
    Defaulted(3)
    Mixed(2)
    Conditional(items.size > 1, "many")
    Early(items)
    Keys(1, "b", true)
    KeyedList(items)
    KeyReturn(items, 2)
    Twelve(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)
    7.Badge()
    Screen(theme.name).Body()
    Capturing(items.size)
    Each(items) { Text("each ${it.label}") }
    Singletons()
}

/** Plain functions over the same classes, which the execution harness can call. */
fun plain(theme: Theme, items: List<Item>): String =
    "${theme.name} ${theme.scaled(2)} ${items.map { it.copy(label = it.label.uppercase()) }}"

fun useAll(): String {
    val items = listOf(Item(1, "one"), Item(2, "two"), Item(3, "three"))
    val host = Host()
    host.onCreate()
    return "${plain(Theme("dark", 4), items)} ${host.contentSet}"
}

fun main() {
    println(useAll())
}
