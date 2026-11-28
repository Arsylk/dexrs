package fx.r8test

class Box(val value: Int, var mutableProp: Int) {
    val customBacked: Int = 7
        get() = field + 1

    fun readSelf(): Int = value
}

open class OpenBox(open val openVal: Int)

object Reader {
    fun readFinal(b: Box): Int = b.value
    fun readCustom(b: Box): Int = b.customBacked
    fun readOpen(o: OpenBox): Int = o.openVal
    fun writeMutable(b: Box, v: Int) {
        b.mutableProp = v
    }
}
