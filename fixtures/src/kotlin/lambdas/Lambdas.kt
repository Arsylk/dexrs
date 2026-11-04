package fx.kotlin.lambdas

import java.util.concurrent.Callable

/** Kotlin fun interface: SAM conversion to a Kotlin interface. */
fun interface Transformer {
    fun transform(x: Int): Int
}

/** Lambdas stored in properties with explicit function types. */
val square: (Int) -> Int = { it * it }
val add: (Int, Int) -> Int = { a, b -> a + b }
val noArgs: () -> String = { "none" }
val unitLambda: (String) -> Unit = { println(it) }
val nullableFn: ((Int) -> Int)? = null

/** Lambdas passed to functions. */
fun applyTwice(x: Int, f: (Int) -> Int): Int = f(f(x))

fun combine(a: Int, b: Int, op: (Int, Int) -> Int): Int = op(a, b)

/** Closures capturing a var: the variable is boxed in a Ref. */
fun counterClosure(): () -> Int {
    var count = 0
    return { count += 1; count }
}

/** Closure capturing several locals of different widths and mutating one. */
fun accumulate(xs: List<Int>): Long {
    var total = 0L
    val weight = 2
    val label = "acc"
    xs.forEach { total += it * weight + label.length }
    return total
}

/** SAM conversion to the Java Runnable interface and to Callable. */
fun runnable(name: String): Runnable = Runnable { println(name) }

fun callable(v: Int): Callable<Int> = Callable { v * 2 }

/** Passing a lambda where a Java SAM type is expected. */
fun runLater(block: () -> Unit): Thread = Thread { block() }

/** Comparator from a lambda and from a reference. */
fun sortedByLength(xs: List<String>): List<String> = xs.sortedWith(Comparator { a, b -> a.length - b.length })

/** Kotlin fun interface SAM conversion. */
fun transformAll(xs: IntArray, t: Transformer): IntArray = IntArray(xs.size) { t.transform(xs[it]) }

fun useTransformer(xs: IntArray): IntArray = transformAll(xs) { it + 1 }

/** Function references: top-level, member, bound, extension, constructor, property. */
fun isEven(x: Int): Boolean = x % 2 == 0

class Scaler(val k: Int) {
    fun scale(x: Int): Int = x * k
    val label: String get() = "x$k"
}

fun String.exclaim(): String = this + "!"

fun references(xs: List<Int>, s: Scaler): String {
    val evens = xs.filter(::isEven)
    val scaled = xs.map(s::scale)
    val unbound = xs.map(Scaler::scale.let { f -> { x: Int -> f(s, x) } })
    val made = listOf(1, 2).map(::Scaler)
    val labels = made.map(Scaler::label)
    val ext = listOf("a").map(String::exclaim)
    val lengths = listOf("ab").map(String::length)
    return "$evens$scaled$unbound$labels$ext$lengths"
}

/** Lambda with a receiver, and a lambda returning a lambda. */
fun withReceiver(): String = StringBuilder().run { append("r"); toString() }

fun curried(a: Int): (Int) -> (Int) -> Int = { b -> { c -> a + b + c } }

/** Lambdas with labels and explicit returns. */
fun firstBig(xs: List<Int>): Int = xs.firstOrNull { x -> x > 10 } ?: -1

fun labeled(xs: List<Int>): Int {
    var n = 0
    xs.forEach lit@{
        if (it < 0) return@lit
        n += it
    }
    return n
}

/** Anonymous function syntax. */
val anon = fun(x: Int): Int { return x + 1 }

/** Lambda capturing this. */
class Holder(val base: Int) {
    fun maker(): () -> Int = { base + 1 }
    fun inc(): (Int) -> Int = fun(x) = x + base
}

fun useAll(): String {
    val c = counterClosure()
    c()
    val r = runnable("r")
    r.run()
    val t = runLater { println("later") }
    val call = callable(3).call()
    return "" + square(3) + add(1, 2) + noArgs() + applyTwice(2, square) + combine(2, 3, add) + c() +
        accumulate(listOf(1, 2)) + call + t.name.length + sortedByLength(listOf("ccc", "a")) +
        useTransformer(intArrayOf(1)).sum() + references(listOf(1, 2, 3), Scaler(2)) + withReceiver() +
        curried(1)(2)(3) + firstBig(listOf(1, 20)) + labeled(listOf(-1, 2)) + anon(1) + Holder(1).maker()() +
        Holder(2).inc()(3) + (nullableFn?.invoke(1) ?: 0)
}

fun main() {
    unitLambda(useAll())
}
