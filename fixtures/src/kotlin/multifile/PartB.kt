@file:JvmMultifileClass
@file:JvmName("Multi")

package fx.kotlin.multifile

/** A private function of the second part, called from the first. */
internal fun suffix(): String = ">"

/** A lateinit top-level property of the second part. */
lateinit var lastName: String

/** A top-level property with a custom getter and no backing field. */
val twice: Int
    get() = hits * 2

/** A generic top-level function. */
fun <T : Comparable<T>> largest(items: List<T>): T? = items.maxOrNull()

/** A @JvmOverloads function in a part: the facade gets each overload. */
@JvmOverloads
fun join(a: String, b: String = "b", c: String = "c"): String {
    lastName = a
    return "$a$b$c"
}

/** A top-level object-typed property with a delegate. */
val lazyValue: String by lazy { "lazy" + PART_A }
