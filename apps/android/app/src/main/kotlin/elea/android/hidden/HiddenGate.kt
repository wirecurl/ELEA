package elea.android.hidden

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.setValue
import elea.core.ApiException
import elea.core.Problem
import elea.core.problem
import elea.store.HiddenArea
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** What opens and closes the area of what the user hides. */
internal interface HiddenDoor {
    suspend fun openWithPassword(password: String)

    suspend fun openWithKey(key: String)

    suspend fun newKey(): String

    suspend fun forgetKey()

    fun close()
}

internal fun doorOf(area: HiddenArea) =
    object : HiddenDoor {
        override suspend fun openWithPassword(password: String) = area.openWithPassword(password)

        override suspend fun openWithKey(key: String) = area.openWithKey(key)

        override suspend fun newKey() = area.newKey()

        override suspend fun forgetKey() = area.forgetKey()

        override fun close() = area.close()
    }

/** Why the area did not open. */
internal sealed interface GateProblem {
    data object WrongPassword : GateProblem

    /** Only the password opens it now, until the finger is set up anew. */
    data object FingerLost : GateProblem

    /** The phone could not keep the key behind the finger. */
    data object NotKept : GateProblem

    /** What Android says about the finger. */
    data class OfFinger(
        val text: String,
    ) : GateProblem

    data class OfServer(
        val problem: Problem,
    ) : GateProblem
}

/**
 * Lets the [user] with this id into the area of what they hide: with the password of their account, or with a key of
 * the server that this phone keeps behind their [finger]. To be used from the main thread.
 */
@Stable
internal class HiddenGate(
    private val door: HiddenDoor,
    private val finger: FingerKeeper,
    private val user: String,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    /** Something is being asked, of the user or of the server. */
    var isBusy by mutableStateOf(false)
        private set

    var problem: GateProblem? by mutableStateOf(null)
        private set

    /** Whether the finger opens it. */
    var hasFinger by mutableStateOf(finger.holds(user))
        private set

    /** The finger was to be set up, and that failed for this reason if there is one to tell. */
    var setUpProblem: GateProblem? by mutableStateOf(null)
        private set

    /** Whether the finger is still to be asked for without the user having to say so, which is once each time. */
    private var isToAsk = true
    private var asking: Job? = null

    val canSetUpFinger: Boolean get() = finger.isPossible

    fun askByItself() {
        if (isToAsk && hasFinger) unlockWithFinger()
    }

    fun unlockWithFinger() =
        act {
            isToAsk = false
            when (val answer = finger.open(user)) {
                is Finger.Shown -> openWith(answer.result)
                is Finger.Refused -> problem = answer.problem?.let(GateProblem::OfFinger)
                Finger.Interrupted -> isToAsk = true
                Finger.Lost -> loseFinger()
            }
        }

    private suspend fun openWith(key: String) =
        try {
            door.openWithKey(key)
        } catch (e: ApiException.Refused) {
            // The server gave another one since, or forgot it with the password it was made for.
            if (e.code != "wrong_key") throw e
            loseFinger()
        }

    private fun loseFinger() {
        finger.forget()
        hasFinger = false
        problem = GateProblem.FingerLost
    }

    /** Opens it with the [password]; from the next time on with the finger if it [remembers][remember]. */
    fun unlockWithPassword(
        password: String,
        remember: Boolean,
    ) = act {
        door.openWithPassword(password)
        if (remember) keepKey()
    }

    /** Has the finger open it from now on, while it is open. */
    fun setUpFinger() = act { keepKey() }

    private suspend fun keepKey() {
        try {
            val answer = finger.keep(user, door.newKey())
            if (answer != Finger.Shown(Unit)) {
                // The key that was kept before no longer counts either.
                finger.forget()
                setUpProblem =
                    when (answer) {
                        Finger.Lost -> GateProblem.NotKept
                        is Finger.Refused -> answer.problem?.let(GateProblem::OfFinger)
                        else -> null
                    }
                door.forgetKey()
            }
        } catch (e: ApiException) {
            setUpProblem = GateProblem.OfServer(e.problem())
        }
        hasFinger = finger.holds(user)
    }

    /** To be called once [setUpProblem] was told. */
    fun toldSetUpProblem() {
        setUpProblem = null
    }

    fun forgetFinger() {
        finger.forget()
        hasFinger = false
        work.launch {
            try {
                door.forgetKey()
            } catch (_: ApiException) {
                // Nobody has it any more.
            }
        }
    }

    /** Who closes it by hand is not asked to open it right again. */
    fun lock() {
        isToAsk = false
        door.close()
    }

    /** The user left the app or the page: who comes back is asked for the finger again. */
    fun leave() {
        // An answer that comes now must not open it for nobody.
        asking?.cancel()
        isToAsk = true
        problem = null
        door.close()
    }

    /** What was typed changed, so what was wrong with it says nothing any more. */
    fun forgetProblem() {
        problem = null
    }

    private fun act(what: suspend () -> Unit) {
        if (isBusy) return
        isBusy = true
        problem = null
        asking =
            work.launch {
                try {
                    what()
                } catch (e: ApiException) {
                    val isWrong = e is ApiException.Refused && e.code == "wrong_password"
                    problem = if (isWrong) GateProblem.WrongPassword else GateProblem.OfServer(e.problem())
                } finally {
                    isBusy = false
                }
            }
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}
