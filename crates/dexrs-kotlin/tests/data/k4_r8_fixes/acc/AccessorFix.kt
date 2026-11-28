package fx.acc

open class Base {
    protected val x: Int = 1
}

class Sub : Base() {
    fun viaOther(b: Base): Int = 0
    fun viaThis(): Int = x
}

class Setter {
    var y: Int = 0
        set(v) {
            field = v + 1
        }
}

object Reader2 {
    fun readSetter(s: Setter): Int = s.y
}
