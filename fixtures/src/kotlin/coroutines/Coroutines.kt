package fx.kotlin.coroutines

import kotlin.coroutines.Continuation
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.intrinsics.COROUTINE_SUSPENDED
import kotlin.coroutines.intrinsics.suspendCoroutineUninterceptedOrReturn
import kotlin.coroutines.resume
import kotlin.coroutines.startCoroutine
import kotlin.coroutines.suspendCoroutine

/** A continuation parked by the suspending functions below; resumed by the driver. */
var parked: Continuation<Int>? = null

/** Suspends until the driver resumes the parked continuation. */
suspend fun await(): Int = suspendCoroutine { cont -> parked = cont }

/** A suspend function with no suspension point. */
suspend fun immediate(x: Int): Int = x + 1

/** Suspend function calling other suspend functions: a state machine with several states. */
suspend fun twoSteps(x: Int): Int {
    val a = await()
    val b = immediate(a)
    val c = await()
    return x + a + b + c
}

/** Suspension inside a loop with locals that live across the suspension. */
suspend fun loop(n: Int): Int {
    var acc = 0
    var i = 0
    while (i < n) {
        val got = await()
        acc += got * i
        i++
    }
    return acc
}

/** try/finally and catch around suspension points. */
suspend fun guarded(fail: Boolean): Int {
    var r = 0
    try {
        r = await()
        if (fail) throw IllegalStateException("fail")
        r += await()
    } catch (e: IllegalStateException) {
        r = -r
    } finally {
        r += 100
    }
    return r
}

/** Suspend lambda and a suspend function type parameter. */
suspend fun applySuspend(x: Int, f: suspend (Int) -> Int): Int = f(x) + f(x + 1)

suspend fun viaLambda(): Int = applySuspend(1) { it + await() }

/** Low-level intrinsic that returns COROUTINE_SUSPENDED by hand. */
suspend fun intrinsic(): Int = suspendCoroutineUninterceptedOrReturn { cont ->
    parked = cont
    COROUTINE_SUSPENDED
}

/** Suspending member function and a suspending extension. */
class Fetcher(val base: Int) {
    suspend fun fetch(): Int = base + await()
    suspend fun Int.plusFetched(): Int = this + fetch()
    suspend fun both(): Int = 1.plusFetched() + intrinsic()
}

/** A sequence builder: yield and yieldAll in a restricted-suspension coroutine. */
fun fibonacci(): Sequence<Int> = sequence {
    var a = 0
    var b = 1
    yield(a)
    while (true) {
        yield(b)
        val next = a + b
        a = b
        b = next
    }
}

fun evensThenOdds(n: Int): Sequence<Int> = sequence {
    for (i in 0 until n step 2) yield(i)
    yieldAll((1 until n step 2).toList())
    yieldAll(fibonacci().take(3))
}

/** Iterator builder. */
fun countdown(from: Int): Iterator<Int> = iterator {
    var i = from
    while (i > 0) yield(i--)
}

/** Drives a coroutine with a plain Continuation, resuming the parked one until completion. */
fun <T> drive(block: suspend () -> T): T {
    var outcome: Result<T>? = null
    block.startCoroutine(object : Continuation<T> {
        override val context: CoroutineContext = EmptyCoroutineContext
        override fun resumeWith(result: Result<T>) {
            outcome = result
        }
    })
    var fuel = 100
    while (outcome == null && fuel-- > 0) {
        val p = parked ?: break
        parked = null
        p.resume(fuel)
    }
    return outcome!!.getOrThrow()
}

fun useAll(): String {
    val a = drive { twoSteps(1) }
    val b = drive { loop(3) }
    val c = drive { guarded(false) } + drive { guarded(true) }
    val d = drive { viaLambda() }
    val e = drive { Fetcher(5).both() + Fetcher(1).fetch() }
    val f = fibonacci().take(5).toList()
    val g = evensThenOdds(6).toList()
    var h = 0
    for (v in countdown(3)) h += v
    return "$a $b $c $d $e $f $g $h"
}

fun main() {
    println(useAll())
}
