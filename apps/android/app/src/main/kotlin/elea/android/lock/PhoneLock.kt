package elea.android.lock

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import androidx.annotation.RequiresApi
import androidx.annotation.StringRes
import elea.android.R
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlin.coroutines.resume

/** What the user is asked to show their finger for. */
internal enum class Question(
    @StringRes val title: Int,
) {
    OPEN(R.string.lock_ask_open),
    TURN_ON(R.string.lock_ask_on),
    TURN_OFF(R.string.lock_ask_off),
}

internal sealed interface Answer {
    data object Yes : Answer

    /** The user called it off, or Android could not ask and says so as [problem]. */
    data class No(
        val problem: String? = null,
    ) : Answer

    /** Android took the question away, as when the user leaves the app. */
    data object Interrupted : Answer
}

/** How the phone itself is locked. */
internal interface PhoneLock {
    /** Whether it has a PIN, a pattern or a password; without one Android knows no fingerprints either. */
    val isSet: Boolean

    /** Asks for a finger or the face, or for the PIN and the like in their place. */
    suspend fun ask(question: Question): Answer
}

/** Has Android ask over the [page] on the screen, with a dialog that outlasts a turn of it. */
internal class AndroidLock(
    private val context: Context,
    private val page: () -> Activity?,
) : PhoneLock {
    override val isSet: Boolean get() = context.getSystemService(KeyguardManager::class.java).isDeviceSecure

    override suspend fun ask(question: Question): Answer {
        val title = context.getString(question.title, context.getString(R.string.app_name))
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            return AskActivity.ask(page() ?: return Answer.Interrupted, title)
        }
        // A look at the phone is enough to open the app, but not to change what it asks for.
        return prompt(title, isConfirmed = question != Question.OPEN)
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private suspend fun prompt(
        title: String,
        isConfirmed: Boolean,
    ): Answer =
        suspendCancellableCoroutine { continuation ->
            val prompt =
                BiometricPrompt
                    .Builder(context)
                    .setTitle(title)
                    .setConfirmationRequired(isConfirmed)
                    .setAllowedAuthenticators(Authenticators.BIOMETRIC_WEAK or Authenticators.DEVICE_CREDENTIAL)
                    .build()
            val signal = CancellationSignal()
            continuation.invokeOnCancellation { signal.cancel() }
            prompt.authenticate(
                signal,
                context.mainExecutor,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) =
                        answer(Answer.Yes)

                    override fun onAuthenticationError(
                        code: Int,
                        text: CharSequence?,
                    ) = answer(answerOf(code, text))

                    private fun answer(answer: Answer) {
                        if (continuation.isActive) continuation.resume(answer)
                    }
                },
            )
        }
}

private fun answerOf(
    code: Int,
    text: CharSequence?,
): Answer =
    when (code) {
        BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> Answer.Interrupted
        BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED -> Answer.No()
        else -> Answer.No(text?.toString())
    }
