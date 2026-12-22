package elea.core

import java.io.IOException
import java.security.cert.CertPathValidatorException
import java.security.cert.CertificateException
import javax.net.ssl.SSLException
import javax.net.ssl.SSLPeerUnverifiedException
import kotlin.time.Duration

/** Why reaching a server, signing in or signing out failed, as the app explains it. */
public sealed interface Problem {
    public data object Unreachable : Problem

    /** The system keeps the app from the local network, where the server is. */
    public data object LocalNetworkDenied : Problem

    public data object UntrustedCertificate : Problem

    /** No secure connection came about, mostly because the server speaks plain HTTP at an `https` address. */
    public data object NoHttps : Problem

    /** The address answers with a redirect, which the app does not follow. */
    public data object Redirected : Problem

    public data object NotElea : Problem

    /** Nobody has an account on the server yet. */
    public data object NeedsSetup : Problem

    /** The server failed or refused for a reason nobody can fix in the app. */
    public data object ServerFailed : Problem

    public data object WrongCredentials : Problem

    public data class TooManyAttempts(
        val retryAfter: Duration?,
    ) : Problem

    /** The person cancelled in the browser. */
    public data object Cancelled : Problem

    /** The browser brought no answer in time. */
    public data object TimedOut : Problem

    /** The sign-in through the browser was interrupted, or the code it brought no longer counts. */
    public data object Expired : Problem

    public data object NoBrowser : Problem

    /** The device token could not be stored safely, so the sign-in was undone. */
    public data object NotStored : Problem
}

public fun ApiException.problem(): Problem =
    when (this) {
        is ApiException.Unreachable -> {
            connection(cause)
        }

        is ApiException.Unexpected -> {
            when (status) {
                in 300..399 -> Problem.Redirected

                // A proxy in front of a server that is down.
                in 502..504 -> Problem.Unreachable

                else -> Problem.NotElea
            }
        }

        is ApiException.Refused -> {
            when (code) {
                "invalid_credentials" -> Problem.WrongCredentials
                "too_many_attempts" -> Problem.TooManyAttempts(retryAfter)
                "invalid_code" -> Problem.Expired
                else -> Problem.ServerFailed
            }
        }
    }

private fun connection(failure: IOException): Problem {
    val causes = failure.causes(MAX_DEPTH).toList()
    return when {
        causes.any { it is CertificateException || it is CertPathValidatorException } -> Problem.UntrustedCertificate
        causes.any { it is SSLPeerUnverifiedException } -> Problem.UntrustedCertificate
        causes.any { it is SSLException } -> Problem.NoHttps
        else -> Problem.Unreachable
    }
}

/** With a name that has several addresses, the failure at one of them carries those at the others as suppressed. */
private fun Throwable.causes(depth: Int): Sequence<Throwable> =
    sequence {
        yield(this@causes)
        if (depth > 0) (listOfNotNull(cause) + suppressed).forEach { yieldAll(it.causes(depth - 1)) }
    }

private const val MAX_DEPTH = 8
