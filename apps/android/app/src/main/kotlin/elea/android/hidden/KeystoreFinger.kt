package elea.android.hidden

import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import elea.android.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.coroutines.resume

/**
 * Keeps the secret under a key of the Android Keystore that works for one use after each look at the finger and that
 * Android throws away once another finger is added.
 */
internal class KeystoreFinger(
    private val context: Context,
    private val directory: File,
) : FingerKeeper {
    private val store by lazy { KeyStore.getInstance(PROVIDER).apply { load(null) } }

    override val isPossible: Boolean
        get() {
            val manager = context.getSystemService(BiometricManager::class.java)
            val answer =
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    manager.canAuthenticate(Authenticators.BIOMETRIC_STRONG)
                } else {
                    @Suppress("DEPRECATION") // There is no other way to ask on Android 10.
                    manager.canAuthenticate()
                }
            return answer == BiometricManager.BIOMETRIC_SUCCESS
        }

    private fun fileOf(user: String) = directory.resolve(user)

    override fun holds(user: String): Boolean = fileOf(user).exists()

    override suspend fun keep(
        user: String,
        secret: String,
    ): Finger<Unit> {
        val cipher = prepared { Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, createKey()) } }
        return afterFinger(cipher ?: return Finger.Lost, R.string.hidden_finger_set_up) {
            it.updateAAD(user.encodeToByteArray())
            val sealed = it.iv + it.doFinal(secret.encodeToByteArray())
            withContext(Dispatchers.IO) {
                directory.mkdirs()
                fileOf(user).writeBytes(sealed)
            }
        }
    }

    override suspend fun open(user: String): Finger<String> {
        val sealed =
            withContext(Dispatchers.IO) {
                try {
                    fileOf(user).readBytes()
                } catch (_: IOException) {
                    null
                }
            }
        if (sealed == null || sealed.size <= IV_BYTES) return Finger.Lost
        val cipher =
            prepared {
                val key = store.getKey(ALIAS, null) as? SecretKey ?: return@prepared null
                Cipher.getInstance(CIPHER).apply {
                    init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
                }
            }
        return afterFinger(cipher ?: return Finger.Lost, R.string.hidden_finger_open) {
            it.updateAAD(user.encodeToByteArray())
            it.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES).decodeToString()
        }
    }

    override fun forget() {
        directory.deleteRecursively()
        guarded { store.deleteEntry(ALIAS) }
    }

    private fun createKey(): SecretKey {
        val spec =
            KeyGenParameterSpec
                .Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(KEY_BITS)
                .setUserAuthenticationRequired(true)
                .setInvalidatedByBiometricEnrollment(true)
        // Before Android 11 a key without a time is for the finger alone and for each use anyway.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            spec.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
        }
        return KeyGenerator
            .getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
            .apply { init(spec.build()) }
            .generateKey()
    }

    /** Null when the keystore fails, as it does with a key that Android has thrown away. */
    private fun <T> guarded(act: () -> T?): T? =
        try {
            act()
        } catch (_: GeneralSecurityException) {
            null
        } catch (_: ProviderException) {
            // How the keystore of some devices reports that it failed.
            null
        }

    /** The keystore takes its time. */
    private suspend fun prepared(act: () -> Cipher?): Cipher? = withContext(Dispatchers.IO) { guarded(act) }

    /** Has [act] use the [cipher] once the finger has set it free. */
    private suspend fun <T> afterFinger(
        cipher: Cipher,
        title: Int,
        act: suspend (Cipher) -> T,
    ): Finger<T> =
        when (val answer = ask(cipher, context.getString(title))) {
            is Finger.Shown -> {
                try {
                    Finger.Shown(act(answer.result))
                } catch (_: GeneralSecurityException) {
                    Finger.Lost
                } catch (_: ProviderException) {
                    Finger.Lost
                } catch (_: IOException) {
                    Finger.Lost
                }
            }

            is Finger.Refused -> {
                answer
            }

            Finger.Interrupted -> {
                Finger.Interrupted
            }

            Finger.Lost -> {
                Finger.Lost
            }
        }

    /** Android's dialog, which outlasts a turn of the screen. */
    private suspend fun ask(
        cipher: Cipher,
        title: String,
    ): Finger<Cipher> =
        suspendCancellableCoroutine { continuation ->
            fun answer(answer: Finger<Cipher>) {
                if (continuation.isActive) continuation.resume(answer)
            }

            val builder =
                BiometricPrompt
                    .Builder(context)
                    .setTitle(title)
                    .setNegativeButton(context.getString(R.string.hidden_finger_not), context.mainExecutor) { _, _ ->
                        answer(Finger.Refused())
                    }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                builder.setAllowedAuthenticators(Authenticators.BIOMETRIC_STRONG)
            }
            val signal = CancellationSignal()
            continuation.invokeOnCancellation { signal.cancel() }
            builder.build().authenticate(
                BiometricPrompt.CryptoObject(cipher),
                signal,
                context.mainExecutor,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) =
                        answer(Finger.Shown(result.cryptoObject?.cipher ?: cipher))

                    override fun onAuthenticationError(
                        code: Int,
                        text: CharSequence?,
                    ) = answer(
                        when (code) {
                            BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> Finger.Interrupted
                            BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED -> Finger.Refused()
                            else -> Finger.Refused(text?.toString())
                        },
                    )
                },
            )
        }

    private companion object {
        const val PROVIDER = "AndroidKeyStore"
        const val ALIAS = "hidden"
        const val CIPHER = "AES/GCM/NoPadding"
        const val KEY_BITS = 256
        const val IV_BYTES = 12
        const val TAG_BITS = 128
    }
}
