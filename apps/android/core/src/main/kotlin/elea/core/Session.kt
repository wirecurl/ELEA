package elea.core

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl
import okhttp3.OkHttpClient
import java.io.IOException

public sealed interface SessionState {
    /** What is stored has not been read yet. */
    public data object Starting : SessionState

    /** There is no account on this device, and nothing of one may stay. */
    public data object SignedOut : SessionState

    /**
     * The server signed this device out. What is stored of [me] stays: signing in again as the same user goes on with
     * it, signing in as someone else replaces it.
     */
    public data class Expired(
        val server: HttpUrl,
        val me: Me,
    ) : SessionState

    /** Signed in, whether or not the server can be reached. [api] stays the same until the device signs in again. */
    public data class SignedIn(
        val api: ApiClient,
        val me: Me,
        val device: SignedInDevice,
    ) : SessionState
}

/** This install as the server lists it among the user's devices. */
public data class SignedInDevice(
    val id: String,
    val name: String,
)

/** The account of this install: the one place that signs in and out and holds the device token. */
public class Session(
    private val http: OkHttpClient,
    private val files: SessionFiles,
    private val scope: CoroutineScope,
) {
    private val changes = Mutex()
    private val _state = MutableStateFlow<SessionState>(SessionState.Starting)
    public val state: StateFlow<SessionState> = _state.asStateFlow()

    /** Restores the account from the device alone; what has changed about it on the server is for [refresh]. */
    public suspend fun restore() {
        changes.withLock {
            if (_state.value != SessionState.Starting) return
            val saved = files.loadAccount()
            _state.value =
                when {
                    saved == null -> SessionState.SignedOut
                    saved.token == null -> SessionState.Expired(saved.server, saved.me)
                    else -> SessionState.SignedIn(client(saved.server, saved.token), saved.me, saved.device)
                }
        }
    }

    /** Signs this device in with a password, which is sent once and not kept. Null when it worked. */
    public suspend fun signIn(
        server: HttpUrl,
        username: String,
        password: String,
        deviceName: String,
    ): Problem? {
        val device =
            try {
                ApiClient(http, server, token = null).createDevice(username.trim(), password, deviceName)
            } catch (e: ApiException) {
                return e.problem()
            }
        return adopt(server, device, deviceName)
    }

    /** Makes the device the server just created the account of this install. */
    internal suspend fun adopt(
        server: HttpUrl,
        created: DeviceCreated,
        deviceName: String,
    ): Problem? =
        changes.withLock {
            val api = client(server, created.token)
            val device = SignedInDevice(created.deviceId, deviceName)
            var adopted = false
            try {
                val me = api.get<Me>("api/me")
                files.saveAccount(SavedAccount(server, me, device, created.token))
                _state.value = SessionState.SignedIn(api, me, device)
                adopted = true
                null
            } catch (e: ApiException) {
                e.problem()
            } catch (_: IOException) {
                Problem.NotStored
            } finally {
                // Nobody would ever use the device, yet it would stay in the user's list.
                if (!adopted) withContext(NonCancellable) { revoke(api, device) }
            }
        }

    /**
     * Revokes this device and then forgets the account. Without the server's answer nothing changes, or the token
     * would go on working for whoever has a copy of it. Null when it worked.
     */
    public suspend fun signOut(): Problem? =
        withContext(NonCancellable) {
            changes.withLock {
                val current = _state.value as? SessionState.SignedIn ?: return@withLock null
                revoke(current.api, current.device) ?: forgetStored()
            }
        }

    /** Forgets the account the server signed out, without signing in again. */
    public suspend fun forget() {
        changes.withLock { if (_state.value is SessionState.Expired) forgetStored() }
    }

    private suspend fun forgetStored(): Problem? {
        try {
            files.saveAccount(null)
        } catch (_: IOException) {
            // The token is worthless by now; the next start finds the account signed out by the server.
        }
        _state.value = SessionState.SignedOut
        return null
    }

    /** Asks the server whether this device is still signed in and what has changed about the user. */
    public suspend fun refresh() {
        val current = _state.first { it != SessionState.Starting } as? SessionState.SignedIn ?: return
        val me =
            try {
                current.api.get<Me>("api/me")
            } catch (_: ApiException) {
                return
            }
        changes.withLock {
            if (_state.value != current || me == current.me) return
            _state.value = current.copy(me = me)
            files.updateAccount { it.copy(me = me) }
        }
    }

    private fun client(
        server: HttpUrl,
        token: String,
    ): ApiClient {
        lateinit var api: ApiClient
        api = ApiClient(http, server, token) { scope.launch { expire(api) } }
        return api
    }

    private suspend fun expire(api: ApiClient) {
        changes.withLock {
            // An answer to a token of before must not sign out who has signed in since.
            val current = (_state.value as? SessionState.SignedIn)?.takeIf { it.api === api } ?: return
            _state.value = SessionState.Expired(api.server, current.me)
            files.updateAccount { it.copy(token = null) }
        }
    }

    private suspend fun revoke(
        api: ApiClient,
        device: SignedInDevice,
    ): Problem? =
        try {
            api.send("DELETE", "api/devices/${device.id}")
            null
        } catch (e: ApiException.Refused) {
            e.problem().takeUnless { e.code == "unauthenticated" || e.code == "device_not_found" }
        } catch (e: ApiException) {
            e.problem()
        }
}
