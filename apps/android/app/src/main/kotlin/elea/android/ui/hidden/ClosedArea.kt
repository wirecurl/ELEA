package elea.android.ui.hidden

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.lifecycle.compose.LifecycleResumeEffect
import elea.android.R
import elea.android.hidden.GateProblem
import elea.android.hidden.HiddenGate
import elea.android.ui.backup.rememberOnResume
import elea.android.ui.components.Form
import elea.android.ui.components.MainButton
import elea.android.ui.components.SwitchRow
import elea.android.ui.components.announced
import elea.android.ui.problemText
import elea.core.Problem
import kotlinx.coroutines.flow.drop

/** The page while nobody has shown that they are the user: says what is behind it and asks for the finger or password. */
@Composable
internal fun ClosedArea(
    gate: HiddenGate,
    onBack: () -> Unit,
) {
    var byPassword by rememberSaveable { mutableStateOf(false) }
    LifecycleResumeEffect(gate) {
        gate.askByItself()
        onPauseOrDispose {}
    }
    Form(stringResource(R.string.hidden), onBack) {
        Text(
            stringResource(R.string.hidden_locked_text),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyLarge,
        )
        if (gate.hasFinger && !byPassword) {
            ProblemText(gate.problem)
            MainButton(
                stringResource(R.string.hidden_unlock_finger),
                busy = gate.isBusy,
                onClick = gate::unlockWithFinger,
            )
            TextButton({ byPassword = true }, Modifier.fillMaxWidth(), enabled = !gate.isBusy) {
                Text(stringResource(R.string.hidden_unlock_password))
            }
        } else {
            PasswordForm(gate)
        }
    }
}

@Composable
private fun PasswordForm(gate: HiddenGate) {
    val password = rememberTextFieldState()
    LaunchedEffect(gate, password) {
        snapshotFlow { password.text.toString() }.drop(1).collect { gate.forgetProblem() }
    }
    val canSetUp = rememberOnResume { gate.canSetUpFinger } && !gate.hasFinger
    var remembers by rememberSaveable { mutableStateOf(true) }
    val submit = {
        if (password.text.isNotEmpty()) gate.unlockWithPassword(password.text.toString(), canSetUp && remembers)
    }
    OutlinedSecureTextField(
        password,
        Modifier.fillMaxWidth().semantics { contentType = ContentType.Password },
        label = { Text(stringResource(R.string.hidden_password, stringResource(R.string.app_name))) },
        isError = gate.problem == GateProblem.WrongPassword,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Go),
        onKeyboardAction = { submit() },
        shape = MaterialTheme.shapes.large,
    )
    ProblemText(gate.problem)
    if (canSetUp) {
        SwitchRow(
            stringResource(R.string.hidden_finger_switch),
            remembers,
            Modifier.clip(MaterialTheme.shapes.large),
            summary = stringResource(R.string.hidden_finger_switch_summary),
        ) { remembers = it }
    }
    MainButton(stringResource(R.string.hidden_unlock), password.text.isNotEmpty(), gate.isBusy, submit)
}

@Composable
private fun ProblemText(problem: GateProblem?) {
    if (problem == null) return
    Text(
        problem.text(),
        Modifier.announced(),
        color = MaterialTheme.colorScheme.error,
        style = MaterialTheme.typography.bodyLarge,
    )
}

@Composable
internal fun GateProblem.text(): String =
    when (this) {
        GateProblem.WrongPassword -> {
            stringResource(R.string.hidden_wrong_password)
        }

        GateProblem.FingerLost -> {
            stringResource(R.string.hidden_finger_lost)
        }

        GateProblem.NotKept -> {
            stringResource(R.string.hidden_finger_failed)
        }

        is GateProblem.OfFinger -> {
            text
        }

        is GateProblem.OfServer -> {
            if (problem == Problem.Unreachable) stringResource(R.string.hidden_offline) else problemText(problem)
        }
    }
