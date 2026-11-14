package dev.axihub.hub

import java.io.File

/**
 * Small files in the app's external files folder (/sdcard/Android/data/dev.axihub/files/) that
 * tools on a computer read over adb, and that the shell worker reads. Other apps cannot read
 * that folder; the shell user can.
 *
 * - `axihub-device.json`: `{"device_id": "<64 hex>", "name": "<device name>", "app_version": "<version>"}`,
 *   so a desktop tool can match an adb device to its AxiHub identity. Nothing secret.
 * - `worker-handshake.json`: `{"uid": <app uid>, "token": "<random>"}`, which the clipboard worker
 *   checks before it accepts a connection (see dev.axihub.worker.WorkerAuth).
 *
 * Plain JVM code (no org.json), so it is unit-tested.
 */
object DeviceFiles {
    const val IDENTITY = "axihub-device.json"
    const val HANDSHAKE = "worker-handshake.json"

    fun identityJson(deviceId: String, name: String, appVersion: String): String =
        "{\"device_id\": ${quote(deviceId)}, \"name\": ${quote(name)}, \"app_version\": ${quote(appVersion)}}\n"

    fun handshakeJson(uid: Int, token: String): String = "{\"uid\": $uid, \"token\": ${quote(token)}}\n"

    /**
     * Writes [content] to [dir]/[name] when it differs from what is there, through a temporary
     * file and a rename so a reader never sees half a file. Returns true when it wrote.
     */
    fun writeIfChanged(dir: File, name: String, content: String): Boolean {
        dir.mkdirs()
        val target = File(dir, name)
        if (target.isFile && runCatching { target.readText() }.getOrNull() == content) return false
        val tmp = File(dir, "$name.tmp")
        tmp.writeText(content)
        if (!tmp.renameTo(target)) {
            // Some file systems refuse to rename over an existing file.
            target.delete()
            if (!tmp.renameTo(target)) {
                tmp.delete()
                target.writeText(content)
            }
        }
        return true
    }

    /** A JSON string literal. */
    fun quote(s: String): String {
        val b = StringBuilder("\"")
        for (ch in s) {
            when {
                ch == '"' -> b.append("\\\"")
                ch == '\\' -> b.append("\\\\")
                ch == '\n' -> b.append("\\n")
                ch == '\r' -> b.append("\\r")
                ch == '\t' -> b.append("\\t")
                ch < ' ' || ch == ' ' || ch == ' ' -> b.append(String.format(java.util.Locale.ROOT, "\\u%04x", ch.code))
                else -> b.append(ch)
            }
        }
        return b.append('"').toString()
    }

    /** A random token for the worker handshake: 32 URL-safe characters. */
    fun newToken(random: java.security.SecureRandom = java.security.SecureRandom()): String {
        val alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
        return (1..32).map { alphabet[random.nextInt(alphabet.length)] }.joinToString("")
    }
}
