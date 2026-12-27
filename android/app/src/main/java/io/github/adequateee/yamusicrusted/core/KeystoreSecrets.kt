package io.github.adequateee.yamusicrusted.core

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import uniffi.yamusic.KeystoreBridge
import java.nio.charset.StandardCharsets
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

class KeystoreSecrets : KeystoreBridge {
    private val keyLock = Any()

    override fun seal(name: String, value: String): String? {
        return try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
            val iv = cipher.iv
            val ciphertext = cipher.doFinal(value.toByteArray(StandardCharsets.UTF_8))
            val ivB64 = Base64.encodeToString(iv, Base64.NO_WRAP)
            val ctB64 = Base64.encodeToString(ciphertext, Base64.NO_WRAP)
            "$FORMAT_PREFIX:$ivB64:$ctB64"
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to seal secret '$name' with AndroidKeyStore", t)
            null
        }
    }

    override fun open(name: String): String? {
        return try {
            // Rust passes the serialized `*_sealed` payload in `name` (matches config::Secrets::open).
            val parts = name.split(':')
            if (parts.size != 3 || parts[0] != FORMAT_PREFIX) {
                Log.w(TAG, "Unexpected sealed secret format")
                return null
            }
            val iv = Base64.decode(parts[1], Base64.NO_WRAP)
            val ciphertext = Base64.decode(parts[2], Base64.NO_WRAP)
            val key = getExistingKey() ?: run {
                Log.w(TAG, "Keystore key missing while opening secret")
                return null
            }
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(GCM_TAG_BITS, iv))
            String(cipher.doFinal(ciphertext), StandardCharsets.UTF_8)
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to open secret from AndroidKeyStore", t)
            null
        }
    }

    override fun forget(name: String) {
        // All secrets share one AES-256-GCM key because open() receives only
        // the serialized ciphertext, not the secret slot name. Keep the shared key intact.
    }

    private fun getExistingKey(): SecretKey? = synchronized(keyLock) {
        val keyStore = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        keyStore.getKey(KEY_ALIAS, null) as? SecretKey
    }

    private fun getOrCreateKey(): SecretKey = synchronized(keyLock) {
        val keyStore = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        val existing = keyStore.getKey(KEY_ALIAS, null) as? SecretKey
        if (existing != null) return existing

        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE_PROVIDER)
        val spec = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        generator.init(spec)
        generator.generateKey()
    }

    private companion object {
        const val TAG = "KeystoreSecrets"
        const val KEYSTORE_PROVIDER = "AndroidKeyStore"
        const val KEY_ALIAS = "yamusic_rusted_secrets_v1"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val GCM_TAG_BITS = 128
        const val FORMAT_PREFIX = "v1"
    }
}
