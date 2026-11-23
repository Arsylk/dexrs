package fx.kotlin.concat18

/** A log of the order in which template operands were evaluated. */
val trace = StringBuilder()

fun tick(tag: String, v: Int): Int {
    trace.append(tag)
    return v
}

fun word(tag: String): String {
    trace.append(tag)
    return tag.uppercase()
}

/** Template operands with side effects, evaluated left to right. */
fun effects(): String = "a=${tick("1", 1)} b=${tick("2", 2)} s=${word("x")}${word("y")}"

/** Increments inside a template. */
fun counters(start: Int): String {
    var i = start
    return "${i++}-${i++}-${++i}-$i"
}

/** Every primitive type and a nullable value in one template. */
fun primitives(b: Byte, s: Short, i: Int, l: Long, f: Float, d: Double, c: Char, z: Boolean, n: String?): String =
    "$b|$s|$i|$l|$f|$d|$c|$z|$n|${n?.length}"

/** A template whose operands are calls on objects with toString, arrays and nested templates. */
class Box(val v: Int) {
    override fun toString(): String = "Box($v)"
}

fun nested(xs: List<Int>): String = "outer[${xs.joinToString { "in${it}" }}] ${Box(xs.size)} ${"${xs.sum()}"}"

/** String plus mixed with templates and characters. */
fun plus(a: String, b: Int): String = a + b + '!' + "$a$b" + (b + 1)

/** A long template that the inline mode compiles into one StringBuilder chain. */
fun long(p: Int): String =
    "p0=$p p1=${p + 1} p2=${p + 2} p3=${p + 3} p4=${p + 4} p5=${p + 5} p6=${p + 6} p7=${p + 7} p8=${p + 8}"

/** A template inside a loop with an accumulator. */
fun loop(n: Int): String {
    var acc = ""
    for (i in 0 until n) acc = "$acc[$i:${tick("L", i) * i}]"
    return acc
}

/** A template whose operand throws, caught by the caller. */
fun throwing(x: Int): String = try {
    "v=${if (x < 0) error("negative") else x} end"
} catch (e: IllegalStateException) {
    "caught ${e.message}"
}

fun useAll(): String {
    trace.setLength(0)
    val a = effects()
    val b = counters(5)
    val c = primitives(1, 2, 3, 4L, 5.5f, 6.25, 'c', true, null) + primitives(-1, -2, -3, -4L, 0f, -0.0, 'z', false, "nn")
    val d = nested(listOf(1, 2, 3))
    val e = plus("q", 9)
    val f = long(10)
    val g = loop(3)
    val h = throwing(1) + throwing(-1)
    return "$a\n$b\n$c\n$d\n$e\n$f\n$g\n$h\n$trace"
}

fun main() {
    println(useAll())
}
