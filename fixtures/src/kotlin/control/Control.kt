package fx.kotlin.control

enum class Day { MON, TUE, WED, THU, FRI, SAT, SUN }

sealed class Expr {
    data class Num(val v: Int) : Expr()
    data class Add(val l: Expr, val r: Expr) : Expr()
    data class Neg(val e: Expr) : Expr()
    object Zero : Expr()
}

/** when with an int subject: constants, several constants per branch, ranges and else. */
fun classify(x: Int): String = when (x) {
    0 -> "zero"
    1, 2, 3 -> "few"
    in 4..9 -> "several"
    in 10 until 100 -> "many"
    !in 0..1000 -> "out of range"
    else -> "lots"
}

/** when with an enum subject (tableswitch over ordinals via a mapping array). */
fun isWeekend(d: Day): Boolean = when (d) {
    Day.SAT, Day.SUN -> true
    Day.MON, Day.TUE, Day.WED, Day.THU, Day.FRI -> false
}

/** when on a string subject: hashCode switch plus equals. */
fun colour(name: String): Int = when (name) {
    "red" -> 0xff0000
    "green" -> 0x00ff00
    "blue", "azure" -> 0x0000ff
    else -> 0
}

/** when without a subject: arbitrary conditions. */
fun grade(score: Int, bonus: Boolean): Char = when {
    score >= 90 || (bonus && score >= 85) -> 'A'
    score >= 80 -> 'B'
    score < 0 -> throw IllegalArgumentException("negative")
    else -> 'C'
}

/** when on a sealed class: exhaustive with smart casts. */
fun eval(e: Expr): Int = when (e) {
    is Expr.Num -> e.v
    is Expr.Add -> eval(e.l) + eval(e.r)
    is Expr.Neg -> -eval(e.e)
    Expr.Zero -> 0
}

/** when with type checks on Any and a subject variable declaration. */
fun describe(x: Any?): String = when (val v = x) {
    null -> "null"
    is Int -> "int ${v + 1}"
    is String -> "string ${v.length}"
    is IntArray -> "ints ${v.size}"
    else -> "other"
}

/** when used as a statement with blocks. */
fun statement(x: Int): Int {
    var r = 0
    when (x % 3) {
        0 -> {
            r += 10
            r *= 2
        }
        1 -> r += 1
        else -> {
            r -= 1
        }
    }
    return r
}

/** for over ranges: inclusive, downTo, step, until, reversed, and a char range. */
fun ranges(n: Int): Int {
    var acc = 0
    for (i in 1..n) acc += i
    for (i in n downTo 1 step 2) acc -= i
    for (i in 0 until n) acc += i * 2
    for (i in (1..n).reversed()) acc += i
    for (c in 'a'..'e') acc += c.code
    for (i in 1..<n) acc -= i
    return acc
}

/** for over collections and arrays, with index and destructuring. */
fun collections(xs: List<String>, arr: IntArray, m: Map<String, Int>): Int {
    var acc = 0
    for (x in xs) acc += x.length
    for ((i, x) in xs.withIndex()) acc += i * x.length
    for (i in xs.indices) acc += i
    for (v in arr) acc += v
    for ((k, v) in m) acc += k.length + v
    xs.forEachIndexed { i, s -> acc += i + s.length }
    return acc
}

/** while and do-while. */
fun whileLoops(n: Int): Int {
    var i = 0
    var acc = 0
    while (i < n) {
        acc += i
        i++
    }
    do {
        acc--
        i--
    } while (i > 0)
    return acc
}

/** Labeled break and continue in nested loops. */
fun labeled(grid: Array<IntArray>): Int {
    var found = -1
    outer@ for (i in grid.indices) {
        for (j in grid[i].indices) {
            if (grid[i][j] < 0) continue@outer
            if (grid[i][j] == 0) {
                found = i * 10 + j
                break@outer
            }
        }
    }
    return found
}

/** Infinite loop with return inside, and a loop with break in a when branch. */
fun search(xs: IntArray, target: Int): Int {
    var i = 0
    while (true) {
        if (i >= xs.size) return -1
        when (xs[i]) {
            target -> return i
            -1 -> break
        }
        i++
    }
    return -2
}

/** if-else chains as expressions and statements. */
fun sign(x: Int): Int = if (x > 0) 1 else if (x < 0) -1 else 0

/** try as an expression. */
fun parse(s: String): Int = try {
    s.toInt()
} catch (e: NumberFormatException) {
    -1
} finally {
    println("parsed")
}

/** Elvis with control flow in loops. */
fun firstLength(xs: List<String?>): Int {
    for (x in xs) {
        val len = x?.length ?: continue
        if (len > 0) return len
    }
    return 0
}

fun useAll(): String {
    val e = Expr.Add(Expr.Num(1), Expr.Neg(Expr.Zero))
    return classify(5) + isWeekend(Day.SAT) + colour("blue") + grade(91, false) + eval(e) + describe(intArrayOf(1)) +
        statement(3) + ranges(5) + collections(listOf("a"), intArrayOf(1), mapOf("k" to 1)) + whileLoops(3) +
        labeled(arrayOf(intArrayOf(1, 0))) + search(intArrayOf(5, 6), 6) + sign(-3) + parse("x") +
        firstLength(listOf(null, "ab"))
}

fun main() {
    println(useAll())
}
