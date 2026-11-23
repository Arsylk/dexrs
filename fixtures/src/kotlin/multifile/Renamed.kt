@file:JvmName("Renamed")

package fx.kotlin.multifile

/** A file facade under another JVM name than the file's. */
fun renamed(x: Int): Int = x * 3

@JvmName("plusOne")
fun increment(x: Int): Int = x + 1

const val RENAMED = 7
