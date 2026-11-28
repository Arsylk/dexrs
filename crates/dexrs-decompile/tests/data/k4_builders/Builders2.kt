// K4-8 builder-row cases (review fixup r2). builders.dex is this file compiled with kotlinc 2.4.21
// (kotlinx-coroutines-core-jvm 1.10.2 on the class path) and dexed with d8, which keeps the
// debug locals (`.restart local` of the continuation alias in trycc's catch block).

package fx.k4b2

import kotlin.coroutines.Continuation
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.suspendCancellableCoroutine

var heldK: CancellableContinuation<Int>? = null

/** A try/catch inside the suspendCancellableCoroutine body (d8 restarts the K debug alias). */
suspend fun trycc(): Int = suspendCancellableCoroutine { cont ->
    try {
        heldK = cont
        check(cont.isActive)
    } catch (e: IllegalStateException) {
        cont.cancel(e)
    }
}

/** An extension function whose builder body holds an anonymous object reading the receiver. */
suspend fun Int.extCc(tag: Int): Int = suspendCancellableCoroutine { cont ->
    val n = this
    object : Runnable {
        override fun run() {
            cont.resumeWith(Result.success(tag + n))
        }
    }.run()
}

fun interface Callback { fun done(value: Int) }

class Service { fun request(x: Int, cb: Callback) = cb.done(x * 2) }

/** The fixture shape: an extension with an anonymous callback resuming with its parameter. */
suspend fun Service.await2(x: Int): Int = suspendCancellableCoroutine { cont ->
    request(x, object : Callback {
        override fun done(value: Int) {
            cont.resumeWith(Result.success(value))
        }
    })
}
