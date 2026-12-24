package elea.android.ui.albums

import android.content.res.Resources
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.AlbumRoute
import elea.android.ui.Nav
import elea.android.ui.components.Form
import elea.android.ui.components.MainButton
import elea.android.ui.components.Page
import elea.android.ui.components.Progress
import elea.android.ui.components.announced
import elea.android.ui.components.pageScroll
import elea.android.ui.household.Asked
import elea.android.ui.household.text
import elea.android.ui.photos.CoverImage
import elea.android.ui.photos.Statement
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.wantCovers
import elea.core.ApiException
import elea.store.AlbumCriteria
import elea.store.AlbumPreview
import elea.store.SearchQuery
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import java.time.LocalDate
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** Makes a smart album, which begins with what it can take over of a [search]. */
@Composable
internal fun NewSmartAlbumPage(
    albums: Albums,
    nav: Nav,
    search: SearchQuery? = null,
) {
    val model =
        viewModel {
            val criteria = search?.rule()?.let(AlbumCriteria.NONE::with) ?: AlbumCriteria.NONE
            SmartAlbumModel(criteria, isNew = true, LocalDate.now()) { name, criteria, _ ->
                albums.library.albumRules.create(name, criteria)
            }
        }
    LaunchedEffect(model, model.saved) {
        val album = model.saved ?: return@LaunchedEffect
        // Its page would not find it before.
        val isThere =
            withTimeoutOrNull(LONGEST_WAIT) { albums.all.first { all -> all.orEmpty().any { it.id == album } } }
        nav.back()
        if (isThere != null) nav.open(AlbumRoute(album))
    }
    CriteriaForm(
        albums,
        model,
        stringResource(R.string.smart_new),
        listOfNotNull(
            stringResource(R.string.smart_new_text),
            if (search?.text.isNullOrBlank()) null else stringResource(R.string.smart_search_words),
        ).joinToString(" "),
        stringResource(R.string.album_create),
        nav,
    )
}

/** Changes the criteria of the smart [album] with this id. */
@Composable
fun CriteriaPage(
    albums: Albums,
    album: String,
    nav: Nav,
) {
    val rules = albums.library.albumRules
    val all by albums.all.collectAsStateWithLifecycle()
    val title = stringResource(R.string.smart_edit_title, all?.firstOrNull { it.id == album }?.name.orEmpty())
    val told = viewModel { Asked { rules.of(album) } }
    LaunchedEffect(told) { if (told.value == null) told.load() }
    val criteria = told.value
    if (criteria == null) return CriteriaToCome(title, told, nav)
    if (criteria.isNewer) {
        val scroll = rememberScrollState()
        return Page(title, scroll.pageScroll(), onBack = nav::back) { covered ->
            Statement(
                R.drawable.lucide_sparkles,
                R.string.smart_newer_title,
                R.string.smart_newer_text,
                scroll,
                covered,
            )
        }
    }
    val model =
        viewModel(key = "form") {
            SmartAlbumModel(criteria, isNew = false, LocalDate.now()) { _, changed, acceptsFuturePhotos ->
                rules.set(album, changed, acceptsFuturePhotos)
                album
            }
        }
    LaunchedEffect(model, model.saved) { if (model.saved != null) nav.back() }
    CriteriaForm(albums, model, title, stringResource(R.string.smart_edit_text), stringResource(R.string.save), nav)
}

private val LONGEST_WAIT = 5.seconds

@Composable
private fun CriteriaToCome(
    title: String,
    told: Asked<AlbumCriteria>,
    nav: Nav,
) = Form(title, nav::back) {
    val failure = told.failure
    if (failure == null) {
        Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), Alignment.Center) { Progress() }
    } else {
        CriteriaProblem(failure)
        OutlinedButton(told::load, Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
            Text(stringResource(R.string.try_again))
        }
    }
}

@Composable
private fun CriteriaForm(
    albums: Albums,
    model: SmartAlbumModel,
    title: String,
    text: String,
    submit: String,
    nav: Nav,
) {
    Form(title, nav::back) {
        Text(
            text,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyLarge,
        )
        if (model.initial.lacksSomething) Note(R.string.smart_gone_title, R.string.smart_gone_text)
        if (model.initial.hasUnknown) Note(R.string.smart_unknown_title, R.string.smart_unknown_text)
        if (model.isNew) NameField(model)
        CriteriaFields(albums, model)
        Preview(albums, model)
        model.failure?.let { CriteriaProblem(it) }
        MainButton(submit, busy = model.busy, onClick = model::submit)
    }
    if (model.asks) {
        FuturePhotosDialog(
            stringResource(R.string.smart_confirm_rule),
            stringResource(R.string.save),
            onConfirm = { model.submit(acceptsFuturePhotos = true) },
            onDismiss = model::dismiss,
        )
    }
}

@Composable
private fun NameField(model: SmartAlbumModel) {
    val problem = model.nameProblem.takeIf { model.hasTried }
    OutlinedTextField(
        model.name,
        Modifier.fillMaxWidth(),
        readOnly = model.busy,
        label = { Text(stringResource(R.string.name)) },
        supportingText = problem?.let { { Text(stringResource(it), Modifier.announced()) } },
        isError = problem != null,
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
        lineLimits = TextFieldLineLimits.SingleLine,
        shape = MaterialTheme.shapes.large,
    )
}

/** Something to know before one changes criteria. */
@Composable
private fun Note(
    title: Int,
    text: Int,
) {
    Surface(
        Modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.secondaryContainer,
    ) {
        Column(Modifier.padding(20.dp), Arrangement.spacedBy(4.dp)) {
            Text(stringResource(title), style = MaterialTheme.typography.titleMedium)
            Text(stringResource(text), style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/** While someone chooses, not every step is worth asking the server. */
private val PAUSE = 300.milliseconds

private const val IN_A_ROW = 6

/** How many photos meet the criteria now, and the newest of them. */
@Composable
private fun Preview(
    albums: Albums,
    model: SmartAlbumModel,
) {
    val criteria = model.criteria
    var preview by remember(model) { mutableStateOf<AlbumPreview?>(null) }
    var shown by remember(model) { mutableStateOf<AlbumCriteria?>(null) }
    var failure by remember(model) { mutableStateOf<ApiException?>(null) }
    var attempt by remember(model) { mutableIntStateOf(0) }
    LaunchedEffect(model, criteria, attempt) {
        failure = null
        if (criteria == null || criteria == shown) return@LaunchedEffect
        delay(PAUSE)
        try {
            preview = albums.library.albumRules.preview(criteria)
            shown = criteria
        } catch (e: ApiException) {
            failure = e
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(
            stringResource(R.string.smart_preview),
            Modifier.semantics { heading() },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.titleSmall,
        )
        val problem = failure
        val known = preview
        when {
            criteria == null -> {
                // A wrong time says so itself.
                if (model.time.problem == null) ToChoose(isLate = model.hasTried)
            }

            problem != null -> {
                CriteriaProblem(problem)
                OutlinedButton({ attempt++ }, Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
                    Text(stringResource(R.string.try_again))
                }
            }

            known == null -> {
                Progress()
            }

            else -> {
                Matches(known, albums, Modifier.alpha(if (criteria == shown) 1f else 0.6f))
            }
        }
    }
}

@Composable
private fun ToChoose(isLate: Boolean) =
    Text(
        stringResource(R.string.smart_preview_choose),
        if (isLate) Modifier.announced() else Modifier,
        color = MaterialTheme.colorScheme.run { if (isLate) error else onSurfaceVariant },
        style = MaterialTheme.typography.bodyMedium,
    )

@Composable
private fun Matches(
    preview: AlbumPreview,
    albums: Albums,
    modifier: Modifier,
) {
    val labels = rememberLabels()
    LaunchedEffect(albums, preview) { albums.covers.wantCovers(preview.covers, PREVIEW_PIXELS) }
    Column(modifier, Arrangement.spacedBy(12.dp)) {
        Text(
            if (preview.count == 0) {
                stringResource(R.string.smart_preview_none)
            } else {
                labels.count(R.plurals.timeline_count, preview.count)
            },
            Modifier.announced(),
            style = MaterialTheme.typography.titleMedium,
        )
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            preview.covers.chunked(IN_A_ROW).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    val tile = Modifier.weight(1f).aspectRatio(1f)
                    row.forEach { CoverImage(it, albums.covers, tile.clip(MaterialTheme.shapes.small)) }
                    repeat(IN_A_ROW - row.size) { Spacer(tile) }
                }
            }
        }
    }
}

/** Enough for a sixth of a phone's width. */
private const val PREVIEW_PIXELS = 256

@Composable
private fun CriteriaProblem(failure: ApiException) =
    Text(
        failure.criteriaText(LocalResources.current),
        Modifier.announced(),
        color = MaterialTheme.colorScheme.error,
        style = MaterialTheme.typography.bodyMedium,
    )

private fun ApiException.criteriaText(resources: Resources): String =
    when {
        isAbout("criteria_gone") -> resources.getString(R.string.smart_refused_gone)
        isAbout("album_not_shareable") -> resources.getString(R.string.smart_refused_shared)
        else -> text(resources)
    }
