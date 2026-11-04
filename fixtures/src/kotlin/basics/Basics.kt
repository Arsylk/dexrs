package fx.kotlin.basics

/** Top-level properties: a val, a var, a computed property and a const. */
val greeting: String = "hello"
var counter: Int = 0
val doubled: Int
    get() = counter * 2
const val LIMIT = 10

/** Top-level function with an expression body. */
fun add(a: Int, b: Int): Int = a + b

/** Block body, if-expression, a local val and var. */
fun clampToLimit(x: Int): Int {
    val over = x > LIMIT
    var result = x
    if (over) {
        result = LIMIT
    }
    return if (result < 0) 0 else result
}

/** Nullable parameter with a safe call and the elvis operator. */
fun lengthOrZero(s: String?): Int = s?.length ?: 0

/** Safe call chains and nullable return. */
fun firstUpper(s: String?): Char? = s?.firstOrNull()?.uppercaseChar()

/** Not-null assertion. */
fun forceLength(s: String?): Int = s!!.length

/** Elvis with a throw and with a return. */
fun requireName(name: String?): String = name ?: throw IllegalArgumentException("name")

fun nameOrEarly(name: String?): Int {
    val n = name ?: return -1
    return n.length
}

/** Smart cast after a null check and after an is-check. */
fun describe(x: Any?): String {
    if (x == null) {
        return "null"
    }
    if (x is String) {
        return "string of ${x.length}"
    }
    return x.toString()
}

/** let, also, apply, run, with scope functions. */
fun scopes(s: String?): Int {
    val a = s?.let { it.length } ?: 0
    val sb = StringBuilder().apply { append(a) }
    val b = sb.also { it.append("!") }.length
    val c = run { a + b }
    return with(sb) { length + c }
}

/** Nullable primitives are boxed. */
fun nullableInt(x: Int?, y: Int?): Int? = if (x == null || y == null) null else x + y

/** A class with a primary constructor, properties with custom accessors and a backing field. */
class Account(val id: Int, initial: Long) {
    var balance: Long = initial
        private set

    var label: String = "acct"
        get() = field.uppercase()
        set(value) {
            field = value.trim()
        }

    val isEmpty: Boolean
        get() = balance == 0L

    fun deposit(amount: Long): Long {
        balance += amount
        return balance
    }
}

/** Unit-returning function with side effects on top-level state. */
fun bump(): Unit {
    counter++
}

fun main() {
    bump()
    val acct = Account(1, 100L)
    acct.deposit(5L)
    acct.label = " main "
    println(greeting + add(1, 2) + clampToLimit(42) + lengthOrZero(null) + firstUpper("x") + forceLength("y"))
    println(requireName("n") + nameOrEarly(null) + describe(3) + scopes("s") + nullableInt(1, null))
    println(acct.balance + acct.label.length + (if (acct.isEmpty) 1 else 0) + doubled)
}
