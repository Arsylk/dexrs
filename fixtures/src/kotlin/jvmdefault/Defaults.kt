package fx.kotlin.jvmdefault

/** An interface with default methods and a default property getter. */
interface Named {
    val name: String
    val title: String
        get() = "Dr. $name"

    fun greet(other: String): String = "hi $other, I am $title"

    fun shout(): String = greet("all").uppercase()
}

/** A generic interface with a default method that calls an abstract one. */
interface Source<T> {
    fun next(): T?

    fun take(n: Int): List<T> {
        val out = ArrayList<T>()
        while (out.size < n) {
            val v = next() ?: break
            out.add(v)
        }
        return out
    }
}

/** Two interfaces with the same default member: the class must choose. */
interface Left {
    fun side(): String = "left"
    fun depth(): Int = 1
}

interface Right {
    fun side(): String = "right"
}

/** An interface extending another and overriding its default. */
interface Loud : Named {
    override fun greet(other: String): String = super.greet(other) + "!"
}

/** A fun interface with a default member. */
fun interface Mapper {
    fun map(x: Int): Int

    fun twice(x: Int): Int = map(map(x))
}

/** An interface with a private default helper and a default with default arguments. */
interface Formatter {
    fun format(x: Int, radix: Int = 10, prefix: String = ""): String = prefix + render(x, radix)

    private fun render(x: Int, radix: Int): String = x.toString(radix)
}

class Person(override val name: String) : Loud

class Counter(private var i: Int) : Source<Int> {
    override fun next(): Int? = if (i > 0) i-- else null
}

class Both : Left, Right {
    override fun side(): String = super<Left>.side() + "+" + super<Right>.side()
}

/** A class that inherits every default unchanged. */
class Plain : Formatter, Left

/** An abstract class implementing an interface without overriding its defaults. */
abstract class Base : Named {
    abstract fun id(): Int

    override val title: String
        get() = "#${id()} $name"
}

class Impl(override val name: String) : Base() {
    override fun id(): Int = name.length
}

fun useAll(): String {
    val p = Person("Ada")
    val a = "${p.title} ${p.greet("Bob")} ${p.shout()}"
    val b = Counter(5).take(3).toString() + Counter(2).take(5)
    val both = Both()
    val c = "${both.side()} ${both.depth()}"
    val m = Mapper { it * 3 }
    val d = "${m.map(2)} ${m.twice(2)}"
    val plain = Plain()
    val e = "${plain.format(255)} ${plain.format(255, 16)} ${plain.format(5, 2, "0b")} ${plain.side()}"
    val impl = Impl("abc")
    val f = "${impl.title} ${impl.greet("x")}"
    return "$a\n$b\n$c\n$d\n$e\n$f"
}

fun main() {
    println(useAll())
}
