package fx.kotlin.multifile

fun useAll(): String {
    val a = wrap("x") + wrap("y")
    val b = pad("ab") + pad("cd", 3) + pad("ef", 4, '-')
    val c = "hello".shout() + " " + "Ada Lovelace King".initials
    val (d, n) = timed { wrap("z") }
    val e = join("1") + join("2", "3") + join("4", "5", "6") + lastName
    val f = "$twice ${largest(listOf(3, 9, 4))} ${largest(emptyList<String>())} $lazyValue $PART_A"
    val g = "${renamed(2)} ${increment(4)} $RENAMED"
    return "$a $b $c $d $n $e $f $g $hits"
}

fun main() {
    println(useAll())
}
