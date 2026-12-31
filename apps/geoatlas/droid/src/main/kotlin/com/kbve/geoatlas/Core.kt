package com.kbve.geoatlas

/** `apps/geoatlas/gdext/src/droid.rs`; the same library, and session, Godot has loaded. */
internal object Core {
    init {
        System.loadLibrary("geoatlas")
    }

    @JvmStatic
    external fun open(dir: String)

    @JvmStatic
    external fun fix(lat: Double, lon: Double, accuracy: Double, ms: Long)

    /** Title and text of a new offer's notice; empty when the last notice must go; else null. */
    @JvmStatic
    external fun screen(lines: Array<String>, ms: Long, zoneMin: Int): Array<String>?

    /** Waits, two seconds at most, until all is saved. */
    @JvmStatic
    external fun flush()
}
