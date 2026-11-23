package fx.kotlin.objects

/** A data object: generated toString, equals and hashCode, no copy or componentN. */
data object Idle

/** A sealed hierarchy of data objects and data classes, the mobywatel shape of UI states. */
sealed interface Screen {
    data object Loading : Screen
    data object Empty : Screen
    data class Content(val items: List<String>, val page: Int = 1) : Screen
    data class Failed(val code: Int, val reason: String?) : Screen
}

/** A sealed class with a data object, a data class and a plain object. */
sealed class Event(val weight: Int) {
    data object Tick : Event(1)
    data class Key(val code: Char, val shift: Boolean) : Event(2)
    object Quit : Event(0) {
        override fun toString(): String = "Quit!"
    }
}

fun describe(s: Screen): String = when (s) {
    Screen.Loading -> "loading"
    Screen.Empty -> "empty"
    is Screen.Content -> "content ${s.items.size} p${s.page}"
    is Screen.Failed -> "failed ${s.code} ${s.reason ?: "?"}"
}

fun weigh(e: Event): Int = when (e) {
    is Event.Tick -> e.weight
    is Event.Key -> if (e.shift) e.weight * 2 else e.weight
    Event.Quit -> -1
}

/** A companion with @JvmStatic members, const vals, a moved field and a private field. */
class Counter private constructor(val start: Int) {
    var value: Int = start
        private set

    fun bump(): Int {
        value += STEP
        total++
        return value
    }

    companion object {
        const val STEP = 2
        const val LABEL = "counter"

        /** Moved to a static field of Counter, with a static accessor on the companion. */
        var total: Int = 0
            private set

        /** Moved to a static field: a val with an initialiser that is not constant. */
        val created: MutableList<Int> = mutableListOf()

        @JvmStatic
        fun of(start: Int): Counter {
            created.add(start)
            return Counter(start)
        }

        @JvmStatic
        val doubled: Int
            get() = total * 2

        fun reset() {
            total = 0
            created.clear()
        }
    }
}

/** A named companion that implements an interface. */
interface Factory<T> {
    fun make(n: Int): T
}

class Token(val text: String) {
    companion object Maker : Factory<Token> {
        @JvmField
        val EMPTY = Token("")

        override fun make(n: Int): Token = Token("t".repeat(n))
    }
}

/** An object with init blocks and state that the initialiser computes. */
object Config {
    val entries: Map<String, Int>
    var loads: Int = 0
    private val order = mutableListOf<String>()

    init {
        order.add("first")
        entries = mapOf("a" to 1, "b" to 2)
    }

    init {
        order.add("second")
        loads = entries.size
    }

    fun get(key: String): Int = entries[key] ?: -1

    fun order(): String = order.joinToString(",")
}

/** An object implementing an interface with a @JvmStatic member. */
object Registry : Factory<String> {
    private var made = 0

    override fun make(n: Int): String {
        made += n
        return "r$n"
    }

    @JvmStatic
    fun made(): Int = made
}

/** A companion whose init block runs in the outer class's <clinit>. */
class Holder {
    companion object {
        val names: List<String>
        var initialised = false

        init {
            names = listOf("x", "y")
            initialised = true
        }
    }
}

/** An interface with a companion holding a constant and a function. */
interface Shape {
    val sides: Int

    companion object {
        const val MAX = 8

        fun clamp(n: Int): Int = n.coerceIn(0, MAX)
    }
}

class Square : Shape {
    override val sides: Int = 4
}

fun useAll(): String {
    val screens = listOf(Screen.Loading, Screen.Empty, Screen.Content(listOf("a", "b")), Screen.Failed(3, null))
    val a = screens.joinToString("|") { describe(it) }
    val b = screens.joinToString("|") { it.toString() }
    val events = listOf(Event.Tick, Event.Key('k', true), Event.Quit)
    val c = events.sumOf { weigh(it) }
    val d = "$Idle ${Idle == Idle} ${Event.Tick} ${Screen.Content(listOf("z")).copy(page = 2)}"
    Counter.reset()
    val counter = Counter.of(3)
    counter.bump()
    counter.bump()
    val e = "${counter.value} ${Counter.total} ${Counter.doubled} ${Counter.created} ${Counter.STEP} ${Counter.LABEL}"
    val f = "${Token.make(3).text} ${Token.EMPTY.text.length} ${Token.Maker.make(1).text}"
    val g = "${Config.get("a")} ${Config.get("q")} ${Config.loads} ${Config.order()}"
    val h = "${Registry.make(2)} ${Registry.make(3)} ${Registry.made()}"
    val i = "${Holder.names} ${Holder.initialised} ${Shape.clamp(11)} ${Square().sides} ${Shape.MAX}"
    return "$a\n$b\n$c\n$d\n$e\n$f\n$g\n$h\n$i"
}

fun main() {
    println(useAll())
}
