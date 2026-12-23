package fx.accessors

/** Private members reached from other classes, in a class whose initialiser has an effect. */
class Owner {
    private var first: String? = null
    private var second: String? = null

    private fun join(a: String, b: String): String = "$a-$b"

    @Synchronized
    fun reset() {
        first = null
        println("reset")
    }

    class Peer(val owner: Owner) {
        fun store(s: String) {
            owner.first = s
        }

        fun load(): String? = owner.first

        fun call(a: String, b: String): String = owner.join(a, b)
    }

    companion object {
        init {
            println("Owner")
        }
    }
}

fun total(size: (Char) -> Int, vararg chars: Char): Int {
    var sum = 0
    for (c in chars) sum += size(c)
    return sum
}

fun ready(): Boolean = System.nanoTime() > 0L

/** A loop at the very start of the method: its header has no block before it. */
fun spin(): String {
    while (true) {
        if (ready()) return "done"
    }
}
