package fx.kotlin.delegation

import kotlin.properties.Delegates
import kotlin.properties.ReadOnlyProperty
import kotlin.properties.ReadWriteProperty
import kotlin.reflect.KProperty

/** Interface used for class delegation. */
interface Store {
    fun put(key: String, value: Int)
    fun get(key: String): Int?
    val size: Int
}

class MapStore : Store {
    private val map = HashMap<String, Int>()
    override fun put(key: String, value: Int) {
        map[key] = value
    }
    override fun get(key: String): Int? = map[key]
    override val size: Int get() = map.size
}

/** Class delegation: every member not overridden forwards to the delegate. */
class CountingStore(private val inner: Store) : Store by inner {
    var puts = 0
        private set

    override fun put(key: String, value: Int) {
        puts++
        inner.put(key, value)
    }
}

/** Custom read-write delegate with a KProperty-based name. */
class Logged<T>(initial: T) : ReadWriteProperty<Any?, T> {
    private var value = initial
    val log = StringBuilder()

    override fun getValue(thisRef: Any?, property: KProperty<*>): T {
        log.append("get:").append(property.name).append(';')
        return value
    }

    override fun setValue(thisRef: Any?, property: KProperty<*>, value: T) {
        log.append("set:").append(property.name).append(';')
        this.value = value
    }
}

/** Read-only delegate built from a lambda. */
fun <T> constant(v: T): ReadOnlyProperty<Any?, T> = ReadOnlyProperty { _, _ -> v }

/** Property delegation of every stdlib kind. */
class Config(map: Map<String, Any?>) {
    val lazyValue: String by lazy { "computed" }
    val lazyUnsafe: Int by lazy(LazyThreadSafetyMode.NONE) { 42 }

    var observed: Int by Delegates.observable(0) { prop, old, new ->
        history += "${prop.name}:$old->$new;"
    }

    var vetoed: Int by Delegates.vetoable(0) { _, _, new -> new >= 0 }

    var late: String by Delegates.notNull()

    val logged: Logged<Double> = Logged(1.5)
    var level: Double by logged

    val fixed: Int by constant(7)

    /** Delegation to a map: the property name is the key. */
    val name: String by map
    val port: Int by map

    var history = ""
}

/** Delegating to another property. */
class Renamed {
    var newName: String = "new"

    @Deprecated("use newName")
    var oldName: String by this::newName
}

/** Local delegated property. */
fun localDelegate(): Int {
    val lazyLocal by lazy { 5 }
    var observedLocal by Delegates.observable(1) { _, _, _ -> }
    observedLocal = lazyLocal + 1
    return observedLocal
}

/** Top-level delegated property. */
val topLazy: List<Int> by lazy { listOf(1, 2, 3) }

fun useAll(): String {
    val store = CountingStore(MapStore())
    store.put("a", 1)
    store.put("b", 2)
    val cfg = Config(mapOf("name" to "svc", "port" to 8080))
    cfg.observed = 3
    cfg.vetoed = -1
    cfg.vetoed = 2
    cfg.late = "set"
    cfg.level = 2.5
    val level = cfg.level
    val r = Renamed()
    @Suppress("DEPRECATION")
    r.oldName = "renamed"
    return "" + store.size + store.get("a") + store.puts + cfg.lazyValue + cfg.lazyUnsafe + cfg.history + cfg.vetoed +
        cfg.late + level + cfg.logged.log + cfg.fixed + cfg.name + cfg.port + r.newName + localDelegate() + topLazy.size
}

fun main() {
    println(useAll())
}
