package elea.android.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.core.Problem
import elea.core.ServerAddress
import kotlin.time.Duration.Companion.minutes

/** What went wrong and what to do about it. */
@Composable
fun problemText(problem: Problem): String {
    val app = stringResource(R.string.app_name)
    return when (problem) {
        Problem.Unreachable -> {
            stringResource(R.string.problem_unreachable)
        }

        Problem.LocalNetworkDenied -> {
            stringResource(R.string.problem_local_network, app)
        }

        Problem.UntrustedCertificate -> {
            stringResource(R.string.problem_certificate)
        }

        Problem.NoHttps -> {
            stringResource(R.string.problem_no_https)
        }

        Problem.Redirected -> {
            stringResource(R.string.problem_redirected)
        }

        Problem.NotElea -> {
            stringResource(R.string.problem_not_elea, app)
        }

        Problem.NeedsSetup -> {
            stringResource(R.string.problem_needs_setup)
        }

        Problem.ServerFailed -> {
            stringResource(R.string.problem_server_failed)
        }

        Problem.WrongCredentials -> {
            stringResource(R.string.problem_wrong_credentials)
        }

        is Problem.TooManyAttempts -> {
            // Rounded up, and a few minutes when the server does not say how long.
            val wait = problem.retryAfter ?: 5.minutes
            val minutes = ((wait.inWholeSeconds + 59) / 60).toInt().coerceAtLeast(1)
            pluralStringResource(R.plurals.problem_too_many_attempts, minutes, minutes)
        }

        Problem.Cancelled -> {
            stringResource(R.string.problem_cancelled)
        }

        Problem.TimedOut -> {
            stringResource(R.string.problem_timed_out)
        }

        Problem.Expired -> {
            stringResource(R.string.problem_expired)
        }

        Problem.NoBrowser -> {
            stringResource(R.string.problem_no_browser)
        }

        Problem.NotStored -> {
            stringResource(R.string.problem_not_stored)
        }
    }
}

@Composable
fun addressText(reason: ServerAddress.Reason): String =
    stringResource(
        when (reason) {
            ServerAddress.Reason.EMPTY -> R.string.address_empty
            ServerAddress.Reason.MALFORMED -> R.string.address_malformed
            ServerAddress.Reason.UNSUPPORTED_SCHEME -> R.string.address_scheme
            ServerAddress.Reason.PLAIN_HTTP -> R.string.address_plain_http
            ServerAddress.Reason.CREDENTIALS -> R.string.address_credentials
            ServerAddress.Reason.QUERY_OR_FRAGMENT -> R.string.address_query
        },
    )
