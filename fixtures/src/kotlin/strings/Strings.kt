package fx.kotlin.strings

data class Item(val name: String, val price: Double)

/** Templates with simple names, expressions, member access and nested templates. */
fun templates(item: Item, qty: Int): String =
    "$qty x ${item.name} at ${item.price * qty} = ${"%.2f".format(item.price * qty)} ${if (qty > 1) "items" else "item"}"

/** Templates with primitives of every type and escapes. */
fun allTypes(b: Byte, s: Short, c: Char, i: Int, l: Long, f: Float, d: Double, z: Boolean): String =
    "b=$b s=$s c=$c i=$i l=$l f=$f d=$d z=$z \$literal \${not} \"quoted\" \n\t\\"

/** Raw strings with trimIndent and trimMargin. */
fun raw(name: String): String {
    val a = """
        Hello, $name!
          indented line
        "quotes" and \backslashes\ stay
        ${'$'}escaped dollar
    """.trimIndent()
    val b = """
        |first
        |second $name
        """.trimMargin()
    val c = """>keep
        the whitespace"""
    return a + b + c
}

/** buildString and StringBuilder chains. */
fun build(xs: List<Int>): String = buildString {
    append("[")
    for ((i, x) in xs.withIndex()) {
        if (i > 0) append(", ")
        append(x)
    }
    append("]")
    appendLine()
    append('c').append(1L).append(2.5).append(true)
}

/** Concatenation with plus and with templates mixed. */
fun concat(a: String, b: Int, c: Any?): String = a + b + c + "!" + "$a$b" + null

/** Unicode: two-, three- and four-byte sequences, embedded NUL, surrogates. */
const val UNICODE = "hé 中文 😀 \u0000 ￿"

/** Multi-line expression string with repeated pieces. */
val LONG = "0123456789".repeat(40) + UNICODE.repeat(3)

/** String comparison, equality and the common operations. */
fun ops(a: String, b: String): Int {
    var n = 0
    if (a == b) n += 1
    if (a === b) n += 2
    if (a.equals(b, ignoreCase = true)) n += 4
    if (a < b) n += 8
    if (a.isEmpty() || b.isBlank()) n += 16
    n += a.length + a.indexOf(b) + a.compareTo(b)
    n += a.substring(0, minOf(1, a.length)).length + a.trim().lowercase().uppercase().reversed().length
    n += a.split(",").size + a.lines().size + (a.toIntOrNull() ?: 0)
    return n
}

/** when on strings and in-checks on strings. */
fun kind(s: String): String = when {
    s.startsWith("#") -> "comment"
    "=" in s -> "assignment"
    s.endsWith(";") -> "statement"
    else -> "other"
}

/** Char operations and string iteration. */
fun letters(s: String): Int {
    var n = 0
    for (c in s) {
        if (c.isLetter()) n++
        if (c in 'a'..'z') n += 2
        n += c.code - 'a'.code
    }
    return n
}

/** String formatting and conversions. */
fun formats(x: Int, d: Double): String = "%05d|%8.3f|%s".format(x, d, x.toString(16)) + x.toString().padStart(4, '0')

fun useAll(): String {
    val item = Item("pen", 1.5)
    return templates(item, 3) + allTypes(1, 2, 'c', 4, 5L, 6f, 7.0, true) + raw("n") + build(listOf(1, 2)) +
        concat("a", 1, null) + UNICODE + LONG.length + ops("a,b", "A") + kind("x=1") + letters("ab1") + formats(7, 1.5)
}

fun main() {
    println(useAll())
}
