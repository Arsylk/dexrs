# Kotlin Class and Coroutine Recovery

Under `--target kotlin`, `dexrs` decodes `kotlin.Metadata` (and recovers bytecode-shaped Kotlin from metadata-stripped R8 APKs via `--kotlin-stripped=auto`), restores primary constructors, property accessors, nullability, and inverts `suspend` state machines and `iterator` builders while checking every emitted unit with the re-lowering verifier.

## Recovered Kotlin class

```kotlin
package fx.kotlin.basics

import kotlin.text.StringsKt

class Account(val id: Int, initial: Long) {
    var balance: Long = initial
        private set
    val isEmpty: Boolean
        get() {
            return if (this.balance != 0L) false else true
        }

    private var label: String? = "acct"

    fun deposit(amount: Long): Long {
        this.balance += amount
        return this.balance
    }
}
```

## Inverted `suspend` functions and `iterator` builders

```kotlin
suspend fun applySuspend(x: Int, f: suspend (Int) -> Int): Int {
    var i = (f.invoke(x) as Number?)!!.toInt()
    return i + (f.invoke(x + 1) as Number?)!!.toInt()
}

suspend fun await(): Int {
    return suspendCoroutine<Int> { continuation2 ->
        parked = continuation2
    }
}

fun countdown(from: Int): Iterator<Int> {
    return iterator({
        var i = from
        while (i > 0) {
            yield(i)
            i--
        }
    })
}
```
