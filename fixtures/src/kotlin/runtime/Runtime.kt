package fx.kotlin.runtime

import java.io.Closeable
import kotlin.coroutines.Continuation
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.coroutineContext
import kotlin.coroutines.resume
import kotlin.coroutines.startCoroutine
import kotlin.coroutines.suspendCoroutine

// --- use { } ----------------------------------------------------------------------------------

/** A resource that records whether it was closed and can fail on close. */
class Res(private val name: String, private val failOnClose: Boolean = false) : Closeable {
    var closed = false
        private set

    fun read(): String = "data:$name"

    override fun close() {
        closed = true
        if (failOnClose) throw IllegalStateException("close $name")
    }
}

/** use { } compiles to a try/catch/finally around closeFinally. */
fun readAll(r: Res): String = r.use { it.read().length.toString() + it.read() }

/** use { } whose block throws, with a close that throws too (suppressed). */
fun readFailing(): String = try {
    Res("b", failOnClose = true).use { error("block") }
} catch (e: IllegalStateException) {
    "${e.message} suppressed=${e.suppressed.map { it.message }}"
}

/** use { } with a non-local return from the block. */
fun firstChar(r: Res): Char {
    r.use { if (it.read().isNotEmpty()) return it.read()[0] }
    return '?'
}

// --- runCatching and Result ----------------------------------------------------------------------

fun parse(s: String): Result<Int> = runCatching { s.toInt() }

fun results(): String {
    val ok = parse("42")
    val bad = parse("x")
    val mapped = ok.map { it * 2 }.getOrDefault(0)
    val recovered = bad.recover { -1 }.getOrThrow()
    val folded = bad.fold(onSuccess = { "s$it" }, onFailure = { "f:${it.javaClass.simpleName}" })
    val chained = "7".runCatching { toInt() + 1 }.onFailure { println("never") }.getOrNull()
    return "${ok.isSuccess} ${bad.isFailure} $mapped $recovered $folded $chained ${bad.exceptionOrNull() != null}"
}

/** A Result returned through a function type: boxed in the lambda's return. */
fun keep(f: () -> Result<String>): String = f().getOrElse { "else" }

// --- buildList, buildMap, buildString ------------------------------------------------------------

fun builders(n: Int): String {
    val list = buildList {
        add(0)
        for (i in 1..n) add(i * i)
        addAll(listOf(-1, -2))
    }
    val map = buildMap<String, Int> {
        put("n", n)
        list.forEach { put("k$it", it) }
    }
    val set = buildSet { list.forEach { add(it % 3) } }
    return "$list ${map.size} $set ${buildString { repeat(n) { append(it) } }}"
}

// --- lateinit ----------------------------------------------------------------------------------

class Late {
    lateinit var name: String
    private lateinit var secret: List<Int>

    fun init() {
        name = "late"
        secret = listOf(1, 2)
    }

    fun ready(): Boolean = this::name.isInitialized

    fun sum(): Int = secret.sum()
}

lateinit var topLate: String

fun lateinits(): String {
    val l = Late()
    val before = l.ready()
    val failure = try {
        l.name
    } catch (e: UninitializedPropertyAccessException) {
        "uninit"
    }
    l.init()
    topLate = "top"
    return "$before $failure ${l.ready()} ${l.name} ${l.sum()} $topLate"
}

// --- value classes, nullable ones included -----------------------------------------------------

@JvmInline
value class Id(val raw: Int) {
    fun next(): Id = Id(raw + 1)
}

@JvmInline
value class Name(val text: String) {
    val size: Int get() = text.length
}

/** A nullable value class over a primitive is boxed; over a reference it stays the reference. */
fun pick(a: Id?, b: Name?): String = "${a?.next()?.raw ?: -1} ${b?.size ?: -1} ${b?.text}"

fun ids(xs: List<Id>): Int = xs.sumOf { it.raw }

fun maybeId(x: Int): Id? = if (x > 0) Id(x) else null

fun valueClasses(): String = "${pick(Id(1), Name("abc"))} ${pick(null, null)} ${ids(listOf(Id(2), Id(3)))} ${maybeId(4)} ${maybeId(0)}"

// --- reified type parameters -------------------------------------------------------------------

inline fun <reified T> List<Any?>.only(): List<T> = filterIsInstance<T>()

inline fun <reified T : Any> nameOf(): String = T::class.java.simpleName

inline fun <reified T> cast(x: Any?): T? = x as? T

fun reified(): String {
    val xs: List<Any?> = listOf(1, "a", 2.0, null, "b", 3)
    return "${xs.only<String>()} ${xs.only<Int>()} ${nameOf<StringBuilder>()} ${cast<String>(1)} ${cast<Int>(5)}"
}

// --- casts to non-null types -------------------------------------------------------------------

fun castNonNull(x: Any?): String = x as String

fun castList(x: Any?): Int = (x as List<*>).size

@Suppress("UNCHECKED_CAST")
fun castGeneric(x: Any?): List<String> = x as List<String>

fun casts(): String {
    val failed = try {
        castNonNull(null)
    } catch (e: NullPointerException) {
        "npe"
    }
    return "${castNonNull("s")} $failed ${castList(listOf(1, 2))} ${castGeneric(listOf("q"))}"
}

// --- coroutines: inline suspend functions, coroutineContext, parameters after a suspension ------

var parked: Continuation<Int>? = null

suspend fun await(): Int = suspendCoroutine { parked = it }

/** A public inline suspend function: kotlinc also writes retry$$forInline. */
suspend inline fun <T> retry(times: Int, block: suspend (Int) -> T): T {
    var last: Throwable? = null
    for (i in 0 until times) {
        try {
            return block(i)
        } catch (e: IllegalStateException) {
            last = e
        }
    }
    throw last ?: IllegalStateException("no attempts")
}

suspend fun retried(): Int = retry(3) { attempt ->
    val v = await()
    if (attempt < 2) error("again $attempt")
    v + attempt
}

/** coroutineContext read inside a suspend function. */
suspend fun contextName(): String {
    val before = coroutineContext[Tag]?.name
    await()
    return "$before ${coroutineContext[Tag]?.name}"
}

class Tag(val name: String) : CoroutineContext.Element {
    override val key: CoroutineContext.Key<*> get() = Key

    companion object Key : CoroutineContext.Key<Tag>
}

/** A suspend lambda that uses its parameter after a suspension point. */
suspend fun lambdaParam(): Int {
    val f: suspend (Int) -> Int = { p ->
        val a = await()
        p * 10 + a
    }
    return f(3) + f(4)
}

/** A suspend function that takes a suspend lambda with a receiver. */
suspend fun <R> withValue(v: String, block: suspend String.() -> R): R = v.block()

suspend fun receiverLambda(): String = withValue("rx") { length.toString() + await() + this }

fun <T> drive(context: CoroutineContext = EmptyCoroutineContext, block: suspend () -> T): T {
    var outcome: Result<T>? = null
    block.startCoroutine(object : Continuation<T> {
        override val context: CoroutineContext = context
        override fun resumeWith(result: Result<T>) {
            outcome = result
        }
    })
    var fuel = 50
    while (outcome == null && fuel-- > 0) {
        val p = parked ?: break
        parked = null
        p.resume(fuel)
    }
    return outcome!!.getOrThrow()
}

fun coroutines(): String {
    val a = drive { retried() }
    val b = drive(Tag("t")) { contextName() }
    val c = drive { lambdaParam() }
    val d = drive { receiverLambda() }
    return "$a $b $c $d"
}

fun useAll(): String {
    val r = Res("a")
    val a = readAll(r) + " " + r.closed
    val b = readFailing()
    val c = firstChar(Res("c"))
    val d = results() + " " + keep { Result.success("kept") } + " " + keep { Result.failure(RuntimeException()) }
    return "$a\n$b\n$c\n$d\n${builders(3)}\n${lateinits()}\n${valueClasses()}\n${reified()}\n${casts()}\n${coroutines()}"
}

fun main() {
    println(useAll())
}
