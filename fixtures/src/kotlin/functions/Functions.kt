package fx.kotlin.functions

/** Default arguments: a synthetic $default bridge with a bitmask. */
fun greet(name: String = "world", punctuation: Char = '!', times: Int = 1): String {
    val sb = StringBuilder()
    repeat(times) { sb.append("hi ").append(name).append(punctuation) }
    return sb.toString()
}

/** Named arguments at the call site. */
fun useNamed(): String = greet(times = 2, name = "named")

/** Vararg parameter, spread operator and a trailing parameter. */
fun sum(vararg xs: Int, scale: Int = 1): Int {
    var s = 0
    for (x in xs) s += x
    return s * scale
}

fun useVararg(arr: IntArray): Int = sum() + sum(1, 2, 3) + sum(*arr, scale = 2) + sum(0, *arr, 9)

/** Extension function and extension property on a library type. */
fun String.shout(): String = uppercase() + "!"
val String.vowels: Int get() = count { it in "aeiou" }

/** Extension on a nullable receiver. */
fun String?.orDash(): String = this ?: "-"

/** Generic extension. */
fun <T> List<T>.secondOrNull(): T? = if (size >= 2) this[1] else null

/** Infix function. */
infix fun Int.pow(e: Int): Int {
    var r = 1
    repeat(e) { r *= this }
    return r
}

/** Operator overloading. */
data class Vec(val x: Int, val y: Int) {
    operator fun plus(o: Vec) = Vec(x + o.x, y + o.y)
    operator fun minus(o: Vec) = Vec(x - o.x, y - o.y)
    operator fun times(k: Int) = Vec(x * k, y * k)
    operator fun unaryMinus() = Vec(-x, -y)
    operator fun get(i: Int) = if (i == 0) x else y
    operator fun invoke(k: Int) = x * k + y
    operator fun compareTo(o: Vec) = (x * x + y * y) - (o.x * o.x + o.y * o.y)
    operator fun contains(v: Int) = v == x || v == y
    operator fun inc() = Vec(x + 1, y + 1)
}

fun useOperators(a: Vec, b: Vec): Int {
    var v = a + b - (a * 2) + (-b)
    v++
    val inside = 3 in v
    return v[0] + v(2) + (if (a < b) 1 else 0) + (if (inside) 1 else 0)
}

/** Local functions capturing locals. */
fun localFunctions(n: Int): Int {
    var acc = 0
    fun addTwice(x: Int) {
        acc += x * 2
    }
    fun fib(k: Int): Int = if (k < 2) k else fib(k - 1) + fib(k - 2)
    addTwice(n)
    return acc + fib(n % 10)
}

/** Tail recursion becomes a loop. */
tailrec fun gcd(a: Int, b: Int): Int = if (b == 0) a else gcd(b, a % b)

tailrec fun countDown(n: Int, acc: Long = 0L): Long = if (n <= 0) acc else countDown(n - 1, acc + n)

/** Inline function with a lambda parameter: inlined at every call site. */
inline fun <T> measure(block: () -> T): T {
    val start = System.nanoTime()
    val r = block()
    val elapsed = System.nanoTime() - start
    if (elapsed < 0) throw IllegalStateException()
    return r
}

/** Inline function with noinline and crossinline parameters. */
inline fun twice(crossinline f: (Int) -> Int, noinline g: (Int) -> Int): (Int) -> Int {
    val h = g
    return { x -> f(f(x)) + h(x) }
}

/** Reified type parameter. */
inline fun <reified T> countOf(xs: List<Any>): Int = xs.count { it is T }

inline fun <reified T : Any> nameOf(): String = T::class.java.simpleName

/** Higher-order functions: taking and returning functions. */
fun compose(f: (Int) -> Int, g: (Int) -> Int): (Int) -> Int = { x -> g(f(x)) }

fun adder(k: Int): (Int) -> Int = { it + k }

fun applyN(n: Int, f: (Int) -> Int, start: Int): Int {
    var v = start
    repeat(n) { v = f(v) }
    return v
}

/** Function with an expression body calling an inline function with a non-local return. */
fun firstEven(xs: List<Int>): Int? {
    xs.forEach { if (it % 2 == 0) return it }
    return null
}

/** Function types with receivers. */
fun buildText(f: StringBuilder.() -> Unit): String = StringBuilder().apply(f).toString()

/** Unit and Nothing returning functions. */
fun sideEffect(list: MutableList<Int>) {
    list.add(1)
}

fun fail(msg: String): Nothing = throw IllegalStateException(msg)

fun useAll(): String {
    val v = Vec(1, 2)
    val m = measure { gcd(48, 18) + countDown(10).toInt() }
    val t = twice({ it + 1 }, { it * 2 })(3)
    val c = compose(adder(1), adder(2))(3) + applyN(3, adder(5), 0)
    val n = countOf<String>(listOf(1, "a", "b")) + nameOf<Vec>().length
    val text = buildText { append("x"); append(1) }
    val list = mutableListOf<Int>()
    sideEffect(list)
    return greet() + useNamed() + useVararg(intArrayOf(4, 5)) + "abc".shout() + "queue".vowels + null.orDash() +
        listOf(1, 2).secondOrNull() + (2 pow 10) + useOperators(v, Vec(3, 4)) + localFunctions(7) + m + t + c + n +
        text + firstEven(listOf(1, 3, 4)) + list.size
}

fun main() {
    println(useAll())
    if (useAll().isEmpty()) fail("empty")
}
