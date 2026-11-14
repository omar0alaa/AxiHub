package dev.axihub.core

import android.content.Context

/**
 * The one piece of glue between the core and Android that is not part of the UniFFI interface
 * (`core/src/android.rs`). iroh's DNS resolver reads the system DNS servers through JNI; without
 * the application context it falls back to public resolvers, which fails on networks that block
 * them (spike S2, finding 2).
 *
 * The library must be loaded with [System.loadLibrary] first so the JVM can bind this function.
 * JNA, which the generated bindings use, then opens the same already-loaded library.
 */
object NativeInit {
    @JvmStatic
    external fun installContext(context: Context)
}
