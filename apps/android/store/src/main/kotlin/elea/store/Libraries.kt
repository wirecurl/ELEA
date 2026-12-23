package elea.store

import androidx.sqlite.SQLiteException
import elea.core.SessionState
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChangedBy
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

/**
 * Has the library open of whoever is signed in, with its store below [files] and its images below [cache], and deletes
 * what the phone keeps of anyone else.
 */
public class Libraries internal constructor(
    private val files: File,
    private val cache: File,
    private val painter: EditPainter,
    private val pause: Duration,
) {
    public constructor(files: File, cache: File, painter: EditPainter) : this(files, cache, painter, 5.seconds)

    private val mutableCurrent = MutableStateFlow<Library?>(null)
    private val mutableFails = MutableStateFlow(false)

    /** Null while nobody is signed in and until the store is open. */
    public val current: StateFlow<Library?> = mutableCurrent.asStateFlow()

    /** Whether the store of who is signed in cannot be opened, most likely because the phone is full. */
    public val fails: StateFlow<Boolean> = mutableFails.asStateFlow()

    /** Follows [session] for as long as it runs. */
    public suspend fun follow(session: Flow<SessionState>) {
        session
            .filter { it != SessionState.Starting }
            // The name of the user may change while the library stays the same.
            .distinctUntilChangedBy { (it as? SessionState.SignedIn)?.api ?: it.userId }
            .collectLatest { state ->
                withContext(NonCancellable) {
                    mutableCurrent.value?.close()
                    mutableCurrent.value = null
                    Library.deleteAllBut(files, cache, state.userId)
                }
                mutableFails.value = false
                if (state is SessionState.SignedIn) open(state)
            }
    }

    /** How many changes of the user [userId] would be lost with what the phone keeps, for whoever is not signed in. */
    public suspend fun unsent(userId: String): Int = Library.unsent(files, userId)

    private suspend fun open(state: SessionState.SignedIn) {
        while (true) {
            try {
                // Cancelled in between, it would stay open for ever.
                withContext(NonCancellable) {
                    mutableCurrent.value = Library.open(files, cache, state.me.id, state.api, painter)
                }
                mutableFails.value = false
                return
            } catch (_: SQLiteException) {
                mutableFails.value = true
                delay(pause)
            }
        }
    }

    /** Whose data the phone keeps; also that of who only has to sign in again. */
    private val SessionState.userId: String?
        get() =
            when (this) {
                is SessionState.SignedIn -> me.id
                is SessionState.Expired -> me.id
                SessionState.SignedOut, SessionState.Starting -> null
            }
}
