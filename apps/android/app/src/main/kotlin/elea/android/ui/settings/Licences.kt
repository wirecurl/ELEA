package elea.android.ui.settings

import android.content.Context
import androidx.annotation.Keep
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.LicenceRoute
import elea.android.ui.Nav
import elea.android.ui.components.GroupRow
import elea.android.ui.components.Page
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.pageScroll
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * A licence whose text the app carries in `assets/licences`. Its name is kept in the release build, since the
 * navigation looks up the enum of a route's argument by it.
 */
@Keep
enum class Licence(
    val title: String,
    val file: String,
) {
    Gpl("GNU GPL 3.0", "GPL-3.0-only.txt"),
    Apache("Apache License 2.0", "Apache-2.0.txt"),
    Mit("MIT License", "MIT.txt"),
    Isc("ISC License", "Lucide.txt"),
    Ofl("SIL Open Font License 1.1", "Fira-Sans.txt"),
}

/** [groups] are the Maven groups of a component, or how they begin. */
internal class Component(
    val name: String,
    val licence: Licence,
    vararg val groups: String,
)

/** What the app is made of besides its own code. */
internal val Components =
    listOf(
        Component("AndroidX, Jetpack Compose", Licence.Apache, "androidx."),
        Component("Kotlin, kotlinx.coroutines, kotlinx.serialization", Licence.Apache, "org.jetbrains."),
        Component("OkHttp, Okio", Licence.Apache, "com.squareup."),
        Component("Guava, JSpecify", Licence.Apache, "com.google.guava", "org.jspecify"),
        Component("Haze", Licence.Apache, "dev.chrisbanes.haze"),
        Component("Rust, image-rs, jni-rs, moxcms, Serde, time", Licence.Apache),
        Component("zmij", Licence.Mit),
        Component("Lucide", Licence.Isc),
        Component("Fira Sans", Licence.Ofl),
    )

@Composable
fun LicencesPage(nav: Nav) {
    val list = rememberLazyListState()
    Page(stringResource(R.string.licences), list.pageScroll(), onBack = nav::back) { covered ->
        LazyColumn(Modifier.fillMaxSize(), list, covered) {
            item {
                RowGroup {
                    GroupRow(stringResource(R.string.app_name), summary = Licence.Gpl.title) {
                        nav.open(LicenceRoute(Licence.Gpl))
                    }
                }
            }
            item {
                RowGroup(label = stringResource(R.string.licences_components)) {
                    Components.forEach {
                        GroupRow(it.name, summary = it.licence.title) { nav.open(LicenceRoute(it.licence)) }
                    }
                }
            }
        }
    }
}

@Composable
fun LicencePage(
    licence: Licence,
    nav: Nav,
) {
    val context = LocalContext.current
    val paragraphs by produceState(emptyList<String>(), licence) {
        value = withContext(Dispatchers.IO) { read(context, licence) }
    }
    val list = rememberLazyListState()
    Page(licence.title, list.pageScroll(), onBack = nav::back) { covered ->
        LazyColumn(Modifier.fillMaxSize(), list, covered) {
            items(paragraphs) {
                Readable {
                    Text(
                        it,
                        Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 6.dp),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
        }
    }
}

private fun read(
    context: Context,
    licence: Licence,
): List<String> {
    val text = context.assets.open("licences/${licence.file}").use { it.readBytes().decodeToString() }
    return text.replace("\r\n", "\n").split(Regex("\n\\s*\n")).filter(String::isNotBlank)
}
