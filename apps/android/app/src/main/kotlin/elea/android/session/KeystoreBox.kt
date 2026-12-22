package elea.android.session

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import elea.core.SecretBox
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Seals with AES-GCM under a key that never leaves the Android Keystore, so a copy of the files is worth nothing. */
class KeystoreBox(
    private val alias: String,
) : SecretBox {
    private val store by lazy { KeyStore.getInstance(PROVIDER).apply { load(null) } }

    override fun seal(plain: ByteArray): ByteArray =
        try {
            val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, key() ?: createKey()) }
            cipher.iv + cipher.doFinal(plain)
        } catch (e: GeneralSecurityException) {
            throw IOException("the keystore cannot seal", e)
        } catch (e: ProviderException) {
            // How the keystore of some devices reports that it failed.
            throw IOException("the keystore cannot seal", e)
        }

    override fun open(sealed: ByteArray): ByteArray? {
        if (sealed.size <= IV_BYTES) return null
        return try {
            val key = key() ?: return null
            val cipher = Cipher.getInstance(CIPHER)
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
            cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
        } catch (_: GeneralSecurityException) {
            null
        } catch (_: ProviderException) {
            null
        }
    }

    private fun key(): SecretKey? = store.getKey(alias, null) as? SecretKey

    private fun createKey(): SecretKey {
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        val spec =
            KeyGenParameterSpec
                .Builder(alias, purposes)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        return KeyGenerator
            .getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
            .apply { init(spec) }
            .generateKey()
    }

    private companion object {
        const val PROVIDER = "AndroidKeyStore"
        const val CIPHER = "AES/GCM/NoPadding"

        /** What the keystore makes for every GCM encryption. */
        const val IV_BYTES = 12
        const val TAG_BITS = 128
    }
}
