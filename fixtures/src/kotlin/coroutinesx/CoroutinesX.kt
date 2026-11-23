package fx.kotlin.coroutinesx

import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.CoroutineName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.produce
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.fold
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.yield
import kotlin.coroutines.resume

/** A suspend function with delay and a loop: a state machine calling kotlinx. */
suspend fun countDown(n: Int): Int {
    var sum = 0
    for (i in n downTo 1) {
        delay(1)
        sum += i
    }
    return sum
}

/** launch into the caller's scope, joining the jobs. */
suspend fun launches(log: MutableList<String>): Int = coroutineScope {
    val a = launch {
        delay(2)
        log.add("a")
    }
    val b = launch(CoroutineName("b")) {
        log.add("b")
        yield()
        log.add("b2")
    }
    a.join()
    b.join()
    log.size
}

/** async and await, alone and in a list. */
suspend fun asyncs(): Int = coroutineScope {
    val one = async { delay(1); 1 }
    val many = (2..4).map { k -> async { k * k } }
    one.await() + many.awaitAll().sum()
}

/** withContext switching to another dispatcher and back. */
suspend fun switched(x: Int): String {
    val off = withContext(Dispatchers.Default) { x * 2 }
    val name = withContext(CoroutineName("named")) { coroutineContext[CoroutineName]?.name }
    return "$off $name"
}

/** A cold flow built with flow { } and its operators. */
fun numbers(limit: Int): Flow<Int> = flow {
    for (i in 1..limit) {
        emit(i)
        if (i % 2 == 0) delay(1)
    }
}

suspend fun flows(): String {
    val list = numbers(6).filter { it % 2 == 1 }.map { it * 10 }.toList()
    val folded = numbers(4).fold(0) { acc, v -> acc + v }
    val first = numbers(100).take(3).first { it > 1 }
    return "$list $folded $first"
}

/** A class exposing a StateFlow over a private MutableStateFlow, the view-model shape. */
class Model {
    private val _state = MutableStateFlow(0)
    val state: StateFlow<Int> = _state.asStateFlow()

    fun increment() {
        _state.value = _state.value + 1
    }

    suspend fun awaitAtLeast(n: Int): Int = state.first { it >= n }
}

suspend fun stateFlows(): String = coroutineScope {
    val model = Model()
    val waiter = async { model.awaitAtLeast(3) }
    repeat(3) {
        yield()
        model.increment()
    }
    "${waiter.await()} ${model.state.value}"
}

/** Channels: a rendezvous channel, a buffered one and produce. */
suspend fun channels(): String = coroutineScope {
    val ch = Channel<Int>()
    launch {
        for (i in 1..3) ch.send(i)
        ch.close()
    }
    var sum = 0
    for (v in ch) sum += v
    val buffered = Channel<String>(capacity = 2)
    buffered.send("x")
    buffered.send("y")
    buffered.close()
    val got = buffered.receive() + buffered.receive()
    val squares = produce { for (i in 1..3) send(i * i) }
    var total = 0
    for (s in squares) total += s
    "$sum $got $total"
}

/** A callback API adapted with suspendCancellableCoroutine. */
interface Callback {
    fun done(value: Int)
}

class Service {
    fun request(x: Int, cb: Callback) {
        cb.done(x + 100)
    }
}

suspend fun Service.await(x: Int): Int = suspendCancellableCoroutine { cont: CancellableContinuation<Int> ->
    cont.invokeOnCancellation { }
    request(x, object : Callback {
        override fun done(value: Int) {
            cont.resume(value)
        }
    })
}

/** A timeout that fires and one that does not. */
suspend fun timeouts(): String {
    val fast = withTimeoutOrNull(1_000) { delay(1); "fast" }
    val slow = withTimeoutOrNull(5) { delay(10_000); "slow" }
    return "$fast $slow"
}

/** An extension on CoroutineScope that launches a child, the usual helper shape. */
fun CoroutineScope.spawn(log: MutableList<String>, tag: String) = launch { log.add(tag) }

fun useAll(): String = runBlocking {
    val log = mutableListOf<String>()
    val a = countDown(4)
    val b = launches(log)
    val c = asyncs()
    val d = switched(21)
    val e = flows()
    val f = stateFlows()
    val g = channels()
    val h = Service().await(5)
    val i = timeouts()
    spawn(log, "s").join()
    "$a $b ${log.sorted()} $c $d\n$e\n$f\n$g\n$h $i"
}

fun main() {
    println(useAll())
}
