@file:JvmName("SpecialKt")

package fx.kotlin.special

import kotlin.jvm.Throws

/** const val becomes a static final field with a ConstantValue. */
const val VERSION = 3
const val NAME = "special"

/** Type aliases disappear at the bytecode level. */
typealias Callback = (Int) -> Unit
typealias StringMap = Map<String, String>

/** Inline value class: methods taking it get mangled names and the wrapper is erased. */
@JvmInline
value class Meters(val value: Double) {
    operator fun plus(o: Meters) = Meters(value + o.value)
    fun toFeet(): Double = value * 3.28084
    override fun toString(): String = "${value}m"
}

fun distance(a: Meters, b: Meters): Meters = a + b

fun boxed(m: Meters?): Any = m ?: Meters(0.0)

/** lateinit property and isInitialized check. */
class Service {
    lateinit var name: String
    lateinit var callback: Callback

    fun ready(): Boolean = this::name.isInitialized && this::callback.isInitialized

    fun start(): String {
        if (!ready()) {
            name = "default"
            callback = { }
        }
        callback(VERSION)
        return name
    }
}

/** @JvmStatic, @JvmField and a const in a companion. */
class Holder(@JvmField val id: Int) {
    @JvmField
    var mutable: Int = 0

    companion object {
        const val MAX = 100
        @JvmField
        val EMPTY = Holder(0)
        @JvmStatic
        fun of(id: Int): Holder = Holder(id.coerceAtMost(MAX))
        @JvmStatic
        val count: Int get() = 1
    }
}

object Util {
    @JvmStatic
    fun twice(x: Int): Int = x * 2

    @JvmField
    val label = "util"
}

/** @JvmOverloads generates one overload per trailing default. */
class Greeter @JvmOverloads constructor(val greeting: String = "hi", val times: Int = 1) {
    @JvmOverloads
    fun greet(name: String, suffix: String = "!", loud: Boolean = false): String {
        val s = "$greeting $name$suffix".repeat(times)
        return if (loud) s.uppercase() else s
    }
}

/** @JvmName renames the JVM method, @Throws declares checked exceptions. */
@JvmName("sumInts")
fun sum(xs: List<Int>): Int = xs.sum()

@JvmName("sumDoubles")
fun sum(xs: List<Double>): Double = xs.sum()

@Throws(java.io.IOException::class, InterruptedException::class)
fun risky(fail: Boolean) {
    if (fail) throw java.io.IOException("io")
}

/** Nothing-returning function and its use in an expression. */
fun fail(msg: String): Nothing = throw IllegalStateException(msg)

fun positive(x: Int): Int = if (x > 0) x else fail("not positive")

/** Unit return in expression position, Unit as a value. */
fun log(msg: String): Unit = println(msg)

fun unitValue(): Any = Unit

fun useCallback(cb: Callback, m: StringMap): Int {
    cb(m.size)
    return m.size
}

/** Platform-type interop with java.lang.String and arrays. */
fun interop(sb: java.lang.StringBuilder): String = sb.append(NAME).toString()

fun useAll(): String {
    val s = Service()
    val h = Holder.of(5)
    h.mutable = 2
    val g = Greeter("yo")
    val m = distance(Meters(1.0), Meters(2.0))
    risky(false)
    return s.start() + h.id + h.mutable + Holder.MAX + Holder.EMPTY.id + Holder.count + Util.twice(2) + Util.label +
        g.greet("x") + g.greet("y", loud = true) + Greeter().greeting + sum(listOf(1)) + sum(listOf(1.0)) +
        positive(1) + unitValue() + useCallback({ log("cb$it") }, mapOf("a" to "b")) + interop(java.lang.StringBuilder()) +
        m.toFeet() + m + boxed(null) + VERSION
}

fun main() {
    log(useAll())
}
