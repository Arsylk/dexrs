package fx.kotlin.collections

data class Person(val name: String, val age: Int, val city: String)

/** Factory functions for immutable and mutable collections. */
fun factories(): Int {
    val list = listOf(3, 1, 2)
    val empty = emptyList<String>()
    val mutable = mutableListOf("a", "b")
    val set = setOf(1, 2, 2, 3)
    val map = mapOf("one" to 1, "two" to 2)
    val mutableMap = mutableMapOf<String, Int>()
    val array = arrayOf("x", "y")
    val ints = intArrayOf(1, 2, 3)
    val longs = longArrayOf(1L, 2L)
    val hash = hashMapOf(1 to "a")
    val linked = linkedSetOf(1, 2)
    val arrayList = arrayListOf(1)
    mutable.add("c")
    mutable += "d"
    mutableMap["k"] = 1
    mutableMap.getOrPut("j") { 2 }
    return list.size + empty.size + mutable.size + set.size + map.size + mutableMap.size + array.size + ints.size +
        longs.size + hash.size + linked.size + arrayList.size
}

/** Chains of map, filter, sortedBy, groupBy, flatMap, take, fold and forEach. */
fun chains(people: List<Person>): String {
    val names = people
        .filter { it.age >= 18 }
        .sortedBy { it.age }
        .map { it.name.uppercase() }
    val byCity = people.groupBy { it.city }
    val totalAge = people.sumOf { it.age }
    val oldest = people.maxByOrNull { it.age }
    val initials = people.flatMap { it.name.toList() }.distinct().take(3)
    val folded = people.fold(0) { acc, p -> acc + p.name.length }
    val any = people.any { it.city == "Oslo" } && people.all { it.age > 0 } && people.none { it.name.isEmpty() }
    val joined = people.joinToString(separator = ";", prefix = "<", postfix = ">") { "${it.name}:${it.age}" }
    val sb = StringBuilder()
    byCity.forEach { (city, members) -> sb.append(city).append(members.size) }
    names.forEachIndexed { i, n -> sb.append(i).append(n) }
    return "$names$byCity$totalAge$oldest$initials$folded$any$joined$sb"
}

/** Destructuring of data classes, pairs, triples, map entries and lists. */
fun destructuring(people: List<Person>, m: Map<String, Int>): Int {
    val (name, age, city) = people[0]
    val (first, _, third) = Triple(1, "skip", 3.0)
    val pair = "a" to 2
    val (k, v) = pair
    val (x, y) = listOf(10, 20)
    var acc = name.length + age + city.length + first + third.toInt() + k.length + v + x + y
    for ((key, value) in m) acc += key.length + value
    m.entries.forEach { (key, value) -> acc += key.length * value }
    val (even, odd) = (1..10).partition { it % 2 == 0 }
    return acc + even.size - odd.size
}

/** Pair and Triple construction, copy and conversion. */
fun pairs(): String {
    val p = Pair("x", 1)
    val q = p.copy(second = 2)
    val t = Triple(p.first, q.second, 3L)
    val swapped = t.second to t.first
    val list = p.toList() + t.toList()
    val zipped = listOf(1, 2).zip(listOf("a", "b"))
    val unzipped = zipped.unzip()
    val assoc = listOf("a", "bb").associate { it to it.length }
    val withIdx = listOf("q").mapIndexed { i, s -> i to s }
    return "$p$q$t$swapped$list$zipped$unzipped$assoc$withIdx"
}

/** Sequences, windows and ranges to collections. */
fun sequences(n: Int): Int {
    val evens = generateSequence(0) { it + 2 }.take(n).toList()
    val windows = (1..n).windowed(2, 1).size
    val chunks = (1..n).chunked(3).size
    val lazy = (1..n).asSequence().map { it * it }.filter { it % 2 == 1 }.sum()
    return evens.sum() + windows + chunks + lazy
}

/** Mutating operations on mutable collections and iterators. */
fun mutation(): Int {
    val list = mutableListOf(5, 3, 1)
    list.sort()
    list.removeAt(0)
    list.add(0, 9)
    val it = list.iterator()
    var acc = 0
    while (it.hasNext()) {
        val v = it.next()
        if (v == 3) it.remove() else acc += v
    }
    val map = mutableMapOf("a" to 1)
    map.remove("a")
    map.putAll(mapOf("b" to 2))
    val set = mutableSetOf(1)
    set.addAll(listOf(2, 3))
    set.retainAll(setOf(2))
    return acc + list.size + map.size + set.size
}

/** Null-safe collection operations and indexing. */
fun nulls(xs: List<Int?>, m: Map<String, Int>): Int {
    val notNull = xs.filterNotNull()
    val first = xs.firstOrNull() ?: 0
    val get = m["missing"] ?: m.getOrDefault("x", 1)
    val idx = notNull.getOrElse(5) { -1 }
    val last = notNull.lastOrNull()?.let { it * 2 } ?: 0
    return notNull.size + first + get + idx + last + (xs.indexOf(null))
}

fun useAll(): String {
    val people = listOf(Person("Ann", 30, "Oslo"), Person("Bob", 17, "Rome"))
    return "" + factories() + chains(people) + destructuring(people, mapOf("k" to 1)) + pairs() + sequences(5) +
        mutation() + nulls(listOf(1, null), mapOf("x" to 2))
}

fun main() {
    println(useAll())
}
