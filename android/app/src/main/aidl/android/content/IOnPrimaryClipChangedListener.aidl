// Copy of the framework's hidden interface, so the shell worker (dev.axihub.worker) can subclass
// its Stub. At run time the worker runs with the boot class path first, where the framework's own
// class of the same name wins; this copy only satisfies the compiler. The app process never loads
// it either, for the same reason. Same technique as scrcpy (Apache-2.0); the two-line interface
// is AOSP's (Apache-2.0).
package android.content;

oneway interface IOnPrimaryClipChangedListener {
    void dispatchPrimaryClipChanged();
}
