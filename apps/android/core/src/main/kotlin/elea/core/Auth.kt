package elea.core

import kotlinx.serialization.Serializable
import okhttp3.HttpUrl

/** Whether an Elea server that people can sign in to answers here; null when one does. */
public suspend fun ApiClient.checkServer(): Problem? =
    try {
        if (get<ServerInfo>("api/server").needsSetup) Problem.NeedsSetup else null
    } catch (e: ApiException.Refused) {
        // Every Elea server knows this path. Others may refuse it in the same shape, as Immich does.
        if (e.status >= 500) Problem.ServerFailed else Problem.NotElea
    } catch (e: ApiException) {
        e.problem()
    }

internal suspend fun ApiClient.createDevice(
    username: String,
    password: String,
    deviceName: String,
): DeviceCreated = send("POST", "api/auth/device", DeviceCreate(username, password, deviceName, PLATFORM))

/** Announces a sign-in through the browser and answers with the page to open there. */
internal suspend fun ApiClient.startAppSignIn(
    redirectUri: String,
    state: String,
    codeChallenge: String,
    deviceName: String,
): HttpUrl {
    val start = AppSignInStart(redirectUri, state, codeChallenge, deviceName, PLATFORM)
    val started = send<AppSignInStart, AppSignInStarted>("POST", "api/auth/app-sign-ins", start)
    // Without a public URL the server names the page relative to the address the app knows. Resolving also refuses
    // every scheme but http and https.
    return server.resolve(started.url) ?: throw ApiException.Unexpected(status = 200)
}

internal suspend fun ApiClient.createDeviceFromCode(
    code: String,
    verifier: String,
): DeviceCreated = send("POST", "api/auth/device/code", DeviceCodeExchange(code, verifier))

private const val PLATFORM = "android"

// Plain classes, whose toString() shows no secret.

@Serializable
internal class DeviceCreated(
    val deviceId: String,
    val token: String,
)

@Serializable
private class DeviceCreate(
    val username: String,
    val password: String,
    val deviceName: String,
    val platform: String,
)

@Serializable
private class DeviceCodeExchange(
    val code: String,
    val codeVerifier: String,
)

@Serializable
private class AppSignInStart(
    val redirectUri: String,
    val state: String,
    val codeChallenge: String,
    val deviceName: String,
    val platform: String,
)

@Serializable
private class AppSignInStarted(
    val url: String,
)
