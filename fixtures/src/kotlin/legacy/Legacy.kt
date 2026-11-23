package fx.kotlin.legacy

import java.util.concurrent.Callable

/** A fun interface converted from lambdas: a class per conversion under -Xsam-conversions=class. */
fun interface Op {
    fun apply(a: Int, b: Int): Int
}

enum class Mode { ADD, MUL, SUB }

/** A data class and an object of the older language version. */
data class Pair2(val a: Int, val b: String)

object Store {
    private val ops = HashMap<Mode, Op>()

    fun put(m: Mode, op: Op) {
        ops[m] = op
    }

    fun run(m: Mode, a: Int, b: Int): Int = ops[m]?.apply(a, b) ?: 0
}

/** A when over an enum: the WhenMappings class. */
fun symbol(m: Mode): String = when (m) {
    Mode.ADD -> "+"
    Mode.MUL -> "*"
    Mode.SUB -> "-"
}

/** Non-capturing and capturing lambdas: classes extending kotlin.jvm.internal.Lambda. */
fun lambdas(k: Int): String {
    val square: (Int) -> Int = { it * it }
    val addK: (Int) -> Int = { it + k }
    var counter = 0
    val bump: () -> Unit = { counter += k }
    bump()
    bump()
    return "${square(3)} ${addK(4)} $counter ${listOf(1, 2, 3).map { it * k }}"
}

/** SAM conversions to Java and Kotlin interfaces. */
fun sams(k: Int): String {
    Store.put(Mode.ADD, Op { a, b -> a + b })
    Store.put(Mode.MUL, Op { a, b -> a * b * k })
    Store.put(Mode.SUB) { a, b -> a - b }
    val r = Runnable { Store.put(Mode.ADD) { a, b -> a + b + k } }
    r.run()
    val c = Callable { "called $k" }
    val sorted = listOf("ccc", "a", "bb").sortedWith(Comparator { x, y -> x.length - y.length })
    return "${Store.run(Mode.ADD, 2, 3)} ${Store.run(Mode.MUL, 2, 3)} ${Store.run(Mode.SUB, 2, 3)} ${c.call()} $sorted"
}

fun twice(x: Int): Int = x * 2

class Scaler(val f: Int) {
    fun scale(x: Int): Int = x * f
}

/** Function references: classes extending FunctionReference under -Xlambdas=class. */
fun references(): String {
    val top = ::twice
    val bound = Scaler(3)::scale
    val unbound = Scaler::scale
    val ctor = ::Scaler
    val prop = Pair2::b
    return "${top(4)} ${bound(4)} ${unbound(Scaler(5), 2)} ${ctor(7).f} ${prop(Pair2(1, "pb"))} ${listOf(1, 2).map(::twice)}"
}

/** An anonymous object and a local function capturing a parameter. */
fun locals(n: Int): String {
    fun go(i: Int): Int = if (i <= 0) 0 else i + go(i - n)
    val o = object : Comparable<Int> {
        override fun compareTo(other: Int): Int = n - other
    }
    return "${go(10)} ${o.compareTo(1)} ${Mode.entries.joinToString { symbol(it) }} ${Pair2(1, "x").copy(a = 2)}"
}

fun useAll(): String = "${lambdas(3)}\n${sams(2)}\n${references()}\n${locals(4)}"

fun main() {
    println(useAll())
}
