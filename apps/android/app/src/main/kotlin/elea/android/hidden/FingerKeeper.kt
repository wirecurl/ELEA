package elea.android.hidden

/** What came of asking for the finger. */
internal sealed interface Finger<out T> {
    data class Shown<T>(
        val result: T,
    ) : Finger<T>

    /** The user called it off, or Android could not ask and says so as [problem]. */
    data class Refused(
        val problem: String? = null,
    ) : Finger<Nothing>

    /** Android took the question away, as when the user leaves the app. */
    data object Interrupted : Finger<Nothing>

    /** What was kept cannot be had any more, as after a new finger was added to the phone. */
    data object Lost : Finger<Nothing>
}

/** Keeps a secret for a user on this phone that only their finger gets out again, never the PIN of the phone. */
internal interface FingerKeeper {
    /** Whether the phone can ask for a finger that is strong enough for it. */
    val isPossible: Boolean

    fun holds(user: String): Boolean

    /** Asks for the finger and keeps [secret] in place of what was kept before. */
    suspend fun keep(
        user: String,
        secret: String,
    ): Finger<Unit>

    /** Asks for the finger and gives what is kept. */
    suspend fun open(user: String): Finger<String>

    fun forget()
}
