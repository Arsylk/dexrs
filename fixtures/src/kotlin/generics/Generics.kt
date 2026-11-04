package fx.kotlin.generics

/** Declaration-site variance: a covariant producer and a contravariant consumer. */
interface Source<out T> {
    fun next(): T
}

interface Sink<in T> {
    fun accept(value: T)
}

class ListSource<out T>(private val items: List<T>) : Source<T> {
    private var i = 0
    override fun next(): T = items[i++ % items.size]
}

class Collector<in T : Any> : Sink<T> {
    val seen = ArrayList<Any>()
    override fun accept(value: T) {
        seen.add(value)
    }
}

/** Invariant generic class with a bounded type parameter and a generic method. */
class Box<T : Comparable<T>>(var value: T) {
    fun isBigger(other: Box<T>): Boolean = value > other.value
    fun <R : Comparable<R>> map(f: (T) -> R): Box<R> = Box(f(value))
    inner class Peek {
        fun get(): T = value
    }
}

/** Multiple constraints with a where clause. */
fun <T> longest(xs: List<T>): T? where T : CharSequence, T : Comparable<T> {
    var best: T? = null
    for (x in xs) {
        if (best == null || x.length > best.length || (x.length == best.length && x > best)) best = x
    }
    return best
}

/** Star projection. */
fun sizeOfAny(xs: List<*>): Int = xs.size

fun firstOrNull(src: Source<*>): Any? = src.next()

fun describe(m: Map<*, *>): String = m.entries.joinToString { "${it.key}=${it.value}" }

/** Use-site variance. */
fun copyInto(from: MutableList<out Number>, to: MutableList<in Number>) {
    for (n in from) to.add(n)
}

fun fill(sink: Sink<String>, n: Int) {
    repeat(n) { sink.accept("s$it") }
}

/** Generic functions with explicit type arguments, nullable bounds and default bound Any?. */
fun <T> identity(x: T): T = x

fun <T : Any> notNull(x: T?): T = x ?: throw IllegalArgumentException()

fun <T> List<T>.penultimate(): T? = if (size < 2) null else this[size - 2]

fun <K, V : Comparable<V>> Map<K, V>.maxKey(): K? = maxByOrNull { it.value }?.key

/** Generic class with Nothing as a bottom type. */
sealed class Maybe<out T> {
    object None : Maybe<Nothing>()
    data class Some<T>(val v: T) : Maybe<T>()

    fun orElse(default: @UnsafeVariance T): T = when (this) {
        None -> default
        is Some -> v
    }
}

/** Generic type with a recursive bound and a companion factory. */
abstract class Node<N : Node<N>> {
    val children = ArrayList<N>()
    abstract fun self(): N
    fun add(child: N): N {
        children.add(child)
        return self()
    }
}

class Tree : Node<Tree>() {
    override fun self(): Tree = this
}

/** Generic interface implemented with concrete and with generic arguments. */
interface Converter<A, B> {
    fun convert(a: A): B
}

class IntToString : Converter<Int, String> {
    override fun convert(a: Int): String = a.toString()
}

class Pipeline<A, B, C>(private val first: Converter<A, B>, private val second: Converter<B, C>) : Converter<A, C> {
    override fun convert(a: A): C = second.convert(first.convert(a))
}

/** Generic arrays and typed array creation. */
inline fun <reified T> pairArray(a: T, b: T): Array<T> = arrayOf(a, b)

fun <T> swap(arr: Array<T>, i: Int, j: Int) {
    val t = arr[i]
    arr[i] = arr[j]
    arr[j] = t
}

fun useAll(): String {
    val src: Source<String> = ListSource(listOf("a", "bb"))
    val anySrc: Source<Any> = src
    val sink = Collector<String>()
    fill(sink, 2)
    val box = Box(3).map { it * 2.5 }
    val peek = Box("p").Peek()
    val to = ArrayList<Any>()
    copyInto(mutableListOf(1, 2.0), to)
    val maybe: Maybe<Int> = Maybe.Some(1)
    val none: Maybe<Int> = Maybe.None
    val tree = Tree().add(Tree()).add(Tree())
    val pipeline = Pipeline(IntToString(), object : Converter<String, Int> { override fun convert(a: String) = a.length })
    val arr = pairArray("x", "y")
    swap(arr, 0, 1)
    return "" + anySrc.next() + sink.seen + box.value + peek.get() + longest(listOf("ab", "cd")) + sizeOfAny(to) +
        firstOrNull(src) + describe(mapOf(1 to "a")) + identity<Int?>(null) + notNull("n") +
        listOf(1, 2, 3).penultimate() + mapOf("k" to 2, "j" to 1).maxKey() + maybe.orElse(0) + none.orElse(9) +
        tree.children.size + pipeline.convert(123) + arr[0]
}

fun main() {
    println(useAll())
}
