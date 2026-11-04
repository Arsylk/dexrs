package fx.kotlin.classes

/** Data class: equals, hashCode, toString, copy and componentN. */
data class Point(val x: Int, val y: Int) {
    val norm: Int get() = x * x + y * y
}

/** Data class with a default and a nullable property. */
data class User(val name: String, val age: Int = 0, val email: String? = null)

/** Sealed hierarchy with objects and data classes. */
sealed class Shape {
    object Empty : Shape()
    data class Circle(val r: Double) : Shape()
    data class Rect(val w: Double, val h: Double) : Shape()
    class Polygon(val sides: Int) : Shape()

    fun area(): Double = when (this) {
        Empty -> 0.0
        is Circle -> 3.14159 * r * r
        is Rect -> w * h
        is Polygon -> sides.toDouble()
    }
}

/** Sealed interface. */
sealed interface Result {
    data class Ok(val value: Int) : Result
    data class Err(val message: String) : Result
}

/** Enum with properties, a constructor, a method and an abstract member. */
enum class Planet(val mass: Double, val radius: Double) {
    MERCURY(3.303e+23, 2.4397e6),
    EARTH(5.976e+24, 6.37814e6) {
        override fun label(): String = "home"
    };

    open fun label(): String = name.lowercase()

    fun gravity(): Double = 6.673e-11 * mass / (radius * radius)
}

/** Object declaration: a singleton with state. */
object Registry {
    private val items = mutableListOf<String>()
    var count: Int = 0
        private set

    fun register(name: String): Int {
        items.add(name)
        count++
        return items.size
    }
}

/** Companion object with a constant, a factory and a property. */
class Temperature private constructor(val kelvin: Double) {
    companion object {
        const val ZERO_C = 273.15
        val absoluteZero = Temperature(0.0)

        fun fromCelsius(c: Double): Temperature = Temperature(c + ZERO_C)
    }

    fun celsius(): Double = kelvin - ZERO_C
}

/** Named companion. */
class Token(val text: String) {
    companion object Factory {
        fun of(text: String) = Token(text.trim())
    }
}

/** Nested and inner classes. */
class Outer(val base: Int) {
    class Nested(val v: Int) {
        fun twice() = v * 2
    }

    inner class Inner(val extra: Int) {
        fun total() = base + extra
    }

    fun makeInner() = Inner(1)
}

/** Interface with default implementations and a property. */
interface Named {
    val name: String
    val display: String get() = "[$name]"
    fun greet(): String = "hi $name"
    fun id(): Int
}

/** Abstract class with a constructor, abstract and open members. */
abstract class Animal(val legs: Int) : Named {
    abstract fun sound(): String
    open fun describe(): String = "$name has $legs legs and says ${sound()}"
    override fun id(): Int = legs
}

/** Concrete class overriding and calling super. */
class Dog(override val name: String) : Animal(4) {
    override fun sound() = "woof"
    override fun describe(): String = super.describe() + "!"
}

/** Open class with secondary constructors and init blocks. */
open class Vehicle(val wheels: Int) {
    var log: String = ""

    init {
        log += "init($wheels)"
    }

    constructor() : this(4) {
        log += ";secondary"
    }

    constructor(wheels: Int, tag: String) : this(wheels) {
        log += ";$tag"
    }
}

class Bike : Vehicle(2)

/** Class with an operator-defined equals override and a custom toString. */
class Money(val cents: Long) {
    override fun equals(other: Any?): Boolean = other is Money && other.cents == cents
    override fun hashCode(): Int = cents.hashCode()
    override fun toString(): String = "$" + cents / 100 + "." + cents % 100
}

fun useAll(): String {
    val p = Point(1, 2)
    val (x, y) = p
    val q = p.copy(y = 5)
    val u = User("u")
    val shapes = listOf(Shape.Empty, Shape.Circle(1.0), Shape.Rect(2.0, 3.0), Shape.Polygon(5))
    val r: Result = if (x > 0) Result.Ok(x) else Result.Err("neg")
    val text = when (r) {
        is Result.Ok -> r.value.toString()
        is Result.Err -> r.message
    }
    Registry.register("a")
    val t = Temperature.fromCelsius(20.0)
    val o = Outer(3)
    val dog = Dog("rex")
    val v = Vehicle(3, "tag")
    return text + y + q + u + shapes.sumOf { it.area() } + Planet.EARTH.label() + Planet.MERCURY.gravity() +
        Registry.count + t.celsius() + Temperature.absoluteZero.kelvin + Token.of(" k ").text +
        Outer.Nested(2).twice() + o.makeInner().total() + dog.describe() + dog.display + dog.greet() + dog.id() +
        v.log + Bike().log + Money(150) + (Money(1) == Money(1)) + p.norm
}

fun main() {
    println(useAll())
}
