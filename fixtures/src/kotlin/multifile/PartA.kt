@file:JvmMultifileClass
@file:JvmName("Multi")

package fx.kotlin.multifile

/** A top-level constant of the first part, inlined at its uses. */
const val PART_A = "a"

/** A top-level property of the first part, with a backing field in the part class. */
var hits: Int = 0

/** A private top-level value: it stays in the part class. */
private val prefix = "<"

fun wrap(s: String): String {
    hits++
    return prefix + s + suffix()
}

/** A function with a default argument: the facade forwards the $default method too. */
fun pad(s: String, width: Int = 6, fill: Char = '.'): String = s.padEnd(width, fill)

/** An extension function and an extension property. */
fun String.shout(): String = uppercase() + "!"

val String.initials: String
    get() = split(' ').filter { it.isNotEmpty() }.joinToString("") { it.first().toString() }

/** An inline function of a part: its body is copied into the callers. */
inline fun <T> timed(block: () -> T): Pair<T, Int> {
    val before = hits
    val r = block()
    return r to (hits - before)
}
