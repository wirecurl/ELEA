package elea.android.ui.settings

import android.app.LocaleConfig
import android.app.LocaleManager
import android.content.Context
import android.os.Build
import android.os.LocaleList
import androidx.annotation.RequiresApi
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceDialog
import elea.android.ui.components.GroupRow
import java.util.Locale

/** The app's own language as Android keeps it, the same as in the system's settings. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
@Composable
internal fun LanguageRow() {
    val context = LocalContext.current
    val manager = remember(context) { context.getSystemService(LocaleManager::class.java) }
    // Changing the language in the system's settings changes the configuration.
    val current = remember(LocalConfiguration.current) { manager.applicationLocales.toLanguageTags() }
    val system = Choice("", stringResource(R.string.language_system))
    val choices = listOf(system) + remember(context) { languages(context) }
    val chosen = choices.firstOrNull { it.value == current } ?: system
    var choosing by rememberSaveable { mutableStateOf(false) }

    val title = stringResource(R.string.language)
    GroupRow(title, icon = R.drawable.lucide_languages, summary = chosen.label) { choosing = true }
    if (choosing) {
        ChoiceDialog(
            title,
            choices,
            chosen.value,
            onChoose = { manager.applicationLocales = LocaleList.forLanguageTags(it) },
        ) { choosing = false }
    }
}

/** The languages the app is translated to, each in its own words. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
private fun languages(context: Context): List<Choice<String>> {
    val locales = LocaleConfig(context).supportedLocales ?: LocaleList.getEmptyLocaleList()
    return (0 until locales.size()).map {
        val locale: Locale = locales[it]
        Choice(locale.toLanguageTag(), locale.getDisplayName(locale).replaceFirstChar { c -> c.titlecase(locale) })
    }
}
