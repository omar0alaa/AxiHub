package dev.axihub.hub

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import dev.axihub.core.SecretStore
import dev.axihub.core.SecretStoreException
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.GCMParameterSpec

/**
 * Keeps the device's secret key encrypted at rest with an Android Keystore key.
 *
 * iroh needs the raw 32-byte key in memory, so the Keystore cannot hold it directly. Instead an
 * AES-256-GCM key that never leaves the Keystore (hardware-backed where the device has it)
 * wraps the secret in `secret_key.keystore`:
 *
 *     byte 0      format version (1)
 *     bytes 1-12  GCM nonce
 *     bytes 13-   ciphertext and 16-byte tag
 *
 * Errors are typed (`SecretStoreException`, the core's `SecretStoreError`) and carry their reason
 * into the core's log and its start error:
 * - `KeyLost`: the file exists but cannot be decrypted (unknown format, the Keystore key is gone
 *   or invalidated, the data was altered). The identity cannot be recovered; the hub does not
 *   start rather than inventing a new identity.
 * - `Unavailable`: the Keystore itself failed; starting again later may work.
 * - `Failed`: reading or writing the file failed.
 */
class KeystoreSecretStore(dataDir: File) : SecretStore {
    private val file = File(dataDir, FILE)

    override fun loadSecretKey(): ByteArray? = guard("reading $FILE") {
        if (!file.exists()) return@guard null
        val blob = file.readBytes()
        if (blob.size <= 1 + NONCE_BYTES || blob[0] != VERSION) throw SecretStoreException.KeyLost("$FILE has an unknown format")
        val key = existingKey() ?: throw SecretStoreException.KeyLost(
            "$FILE exists but its Keystore key is gone (app data restored or Keystore reset); " +
                "the device identity cannot be recovered",
        )
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, blob, 1, NONCE_BYTES))
        cipher.updateAAD(AAD)
        cipher.doFinal(blob, 1 + NONCE_BYTES, blob.size - 1 - NONCE_BYTES)
    }

    override fun storeSecretKey(key: ByteArray) = guard("writing $FILE") {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, existingKey() ?: createKey())
        cipher.updateAAD(AAD)
        val sealed = cipher.doFinal(key)
        val nonce = cipher.iv
        if (nonce.size != NONCE_BYTES) throw SecretStoreException.Failed("unexpected nonce size ${nonce.size}")
        val tmp = File(file.parentFile, "$FILE.tmp")
        tmp.writeBytes(byteArrayOf(VERSION) + nonce + sealed)
        if (!tmp.renameTo(file)) throw SecretStoreException.Failed("could not replace $FILE")
    }

    /** Turns platform exceptions into the core's typed errors, keeping their message. */
    private inline fun <T> guard(what: String, block: () -> T): T = try {
        block()
    } catch (e: SecretStoreException) {
        throw e
    } catch (e: AEADBadTagException) {
        throw SecretStoreException.KeyLost("$what: the data does not match its Keystore key (${e.message ?: "bad tag"})")
    } catch (e: KeyPermanentlyInvalidatedException) {
        throw SecretStoreException.KeyLost("$what: the Keystore key was invalidated (${e.message})")
    } catch (e: GeneralSecurityException) {
        throw SecretStoreException.Unavailable("$what: Android Keystore: ${e.javaClass.simpleName}: ${e.message}")
    } catch (e: ProviderException) {
        throw SecretStoreException.Unavailable("$what: Android Keystore: ${e.javaClass.simpleName}: ${e.message}")
    } catch (e: IOException) {
        throw SecretStoreException.Failed("$what: ${e.javaClass.simpleName}: ${e.message}")
    }

    override fun describe(): String = "Android Keystore, AES-256-GCM (${securityLevel()})"

    private fun keyStore(): KeyStore = KeyStore.getInstance(PROVIDER).apply { load(null) }

    private fun existingKey(): SecretKey? = keyStore().getKey(ALIAS, null) as SecretKey?

    private fun createKey(): SecretKey {
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                // The hub must start at boot before anyone unlocks the screen, so no user
                // authentication is required to use the key.
                .setUserAuthenticationRequired(false)
                .build(),
        )
        return gen.generateKey()
    }

    private fun securityLevel(): String = runCatching {
        val key = existingKey() ?: return "key not created yet"
        val info = SecretKeyFactory.getInstance(key.algorithm, PROVIDER).getKeySpec(key, KeyInfo::class.java) as KeyInfo
        if (Build.VERSION.SDK_INT >= 31) {
            when (info.securityLevel) {
                KeyProperties.SECURITY_LEVEL_STRONGBOX -> "StrongBox"
                KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT -> "trusted environment"
                KeyProperties.SECURITY_LEVEL_SOFTWARE -> "software"
                else -> "security level unknown"
            }
        } else {
            @Suppress("DEPRECATION")
            if (info.isInsideSecureHardware) "secure hardware" else "software"
        }
    }.getOrElse { "security level unknown" }

    companion object {
        const val FILE = "secret_key.keystore"
        private const val PROVIDER = "AndroidKeyStore"
        private const val ALIAS = "axihub-device-key-wrap"
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        private const val NONCE_BYTES = 12
        private const val TAG_BITS = 128
        private const val VERSION: Byte = 1
        private val AAD = "AxiHub device secret key v1".toByteArray()
    }
}
