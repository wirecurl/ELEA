package elea.android.ui.space

import android.app.PendingIntent
import android.content.ContentResolver
import android.os.Build
import android.provider.MediaStore
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.RequiresApi
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.backup.AllowButton
import elea.android.ui.backup.AttentionCard
import elea.android.ui.backup.counted
import elea.android.ui.backup.mediaPermissions
import elea.android.ui.backup.openAppSettings
import elea.android.ui.backup.rememberOnResume
import elea.android.ui.backup.rememberPermissionRequest
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceDialog
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Form
import elea.android.ui.components.GroupRow
import elea.android.ui.components.MainButton
import elea.android.ui.components.Page
import elea.android.ui.components.PageScroll
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.SwitchRow
import elea.android.ui.components.announced
import elea.android.ui.components.pageBarBottom
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.Labels
import elea.android.ui.photos.PhotoGrid
import elea.android.ui.photos.rememberLabels
import elea.media.MediaStoreIndex
import elea.store.Amount
import elea.store.Library
import elea.store.PhoneMedia
import elea.store.Space
import elea.store.SpaceProblem
import elea.store.SpaceState
import elea.store.Stays
import elea.store.total
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Removes from the phone what is safe on the server, after the user has seen what that is. */
@RequiresApi(Build.VERSION_CODES.R)
@Composable
internal fun FreeSpacePage(
    library: Library,
    nav: Nav,
) {
    val space = library.space
    val state by space.state.collectAsStateWithLifecycle()
    val offered = rememberOffered(library)
    val picks = rememberPicks(offered)
    val labels = rememberLabels()
    val access = rememberOnResume { MediaStoreIndex(it).access() }
    AndroidQuestion(space, offered.media, state)
    when (val shown = state) {
        SpaceState.Idle -> {
            if (access.all && access.locations) {
                Offer(space, offered, picks, labels, nav::back)
            } else {
                NoAccess(nav::back)
            }
        }

        is SpaceState.Checking -> {
            Checking(shown, labels, space::cancel)
        }

        is SpaceState.Checked -> {
            Checked(shown, labels, space::proceed, space::dismiss)
        }

        is SpaceState.Asking -> {
            Form(stringResource(R.string.space_title), nav::back) { Explained(R.string.space_asking) }
        }

        is SpaceState.Done -> {
            val close = {
                space.dismiss()
                nav.back()
            }
            BackHandler(onBack = close)
            Form(stringResource(outcomeTitle(shown)), close) {
                Text(outcome(shown, labels), Modifier.announced(), style = MaterialTheme.typography.bodyLarge)
                MainButton(stringResource(R.string.space_close), onClick = close)
            }
        }
    }
}

/** Shows Android's question when it is due; what became of it shows once the app is in front again. */
@RequiresApi(Build.VERSION_CODES.R)
@Composable
private fun AndroidQuestion(
    space: Space,
    media: MediaStoreIndex,
    state: SpaceState,
) {
    val resolver = LocalContext.current.contentResolver
    val launcher =
        rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) {
            space.returned(media)
        }
    LaunchedEffect(state) {
        if (state !is SpaceState.Asking || state.isShown) return@LaunchedEffect
        val question = withContext(Dispatchers.IO) { resolver.questionAbout(state.files) }
        space.shown()
        if (question != null) {
            launcher.launch(IntentSenderRequest.Builder(question.intentSender).build())
        } else {
            space.returned(media)
        }
    }
}

/** Null when Android will not ask, as when the memory card was just taken out. */
@RequiresApi(Build.VERSION_CODES.R)
internal fun ContentResolver.questionAbout(files: List<PhoneMedia>): PendingIntent? =
    try {
        MediaStore.createDeleteRequest(this, files.map { MediaStoreIndex.uriOf(it.key, it.kind) })
    } catch (_: IllegalArgumentException) {
        null
    }

/** What can go, all of it picked, for the user to look through and to leave out what should stay. */
@Composable
private fun Offer(
    space: Space,
    offered: Offered,
    picks: Picks,
    labels: Labels,
    onBack: () -> Unit,
) {
    val spares = offered.spares
    val empty = rememberScrollState()
    val nothing = spares?.all?.isEmpty() == true
    var barHeight by remember { mutableStateOf(0.dp) }
    val density = LocalDensity.current
    Box(Modifier.fillMaxSize()) {
        Page(
            stringResource(R.string.space_title),
            remember(picks, nothing) { PageScroll { if (nothing) empty.value else picks.grid.offset } },
            onBack = onBack,
        ) { covered ->
            when {
                spares == null -> {
                    Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
                }

                nothing -> {
                    Column(Modifier.fillMaxSize().verticalScroll(empty).padding(covered)) {
                        Rules(space, R.string.space_none)
                    }
                }

                else -> {
                    PhotoGrid(
                        picks.grid,
                        offered.images,
                        picks.selection,
                        labels,
                        absent = { null },
                        marksShared = false,
                        onOpen = picks.selection::toggle,
                        onMenu = null,
                        Modifier.fillMaxSize(),
                        covered.above(barHeight),
                        pageBarBottom(),
                    ) { Rules(space, R.string.space_text) }
                }
            }
        }
        if (spares == null || nothing) return@Box
        val picked = picks.selection.keys
        val going = remember(spares, picked) { spares.all.filter { it.key in picked } }
        val amount = total(going)
        Surface(
            Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .onSizeChanged { barHeight = with(density) { it.height.toDp() } },
            color = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            HorizontalDivider()
            val sides = WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal)
            Readable(Modifier.windowInsetsPadding(sides)) {
                Column(Modifier.padding(horizontal = 20.dp, vertical = 12.dp), Arrangement.spacedBy(8.dp)) {
                    Text(
                        if (going.isEmpty()) {
                            stringResource(R.string.space_nothing_picked)
                        } else {
                            described(
                                amount,
                                labels,
                            )
                        },
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    MainButton(
                        stringResource(R.string.space_free_up, labels.bytes(amount.bytes)),
                        enabled = going.isNotEmpty(),
                    ) { space.check(offered.media, going) }
                }
            }
        }
    }
}

@Composable
private fun PaddingValues.above(bar: Dp): PaddingValues {
    val direction = LocalLayoutDirection.current
    return PaddingValues(
        start = calculateStartPadding(direction),
        top = calculateTopPadding(),
        end = calculateEndPadding(direction),
        bottom = maxOf(bar, WindowInsets.safeDrawing.asPaddingValues().calculateBottomPadding()) + 16.dp,
    )
}

/** What the choices of [SpaceRules.keepDays][elea.store.SpaceRules.keepDays] are. */
private val KEPT_DAYS = listOf(7, 30, 90, null)

@Composable
private fun Rules(
    space: Space,
    text: Int,
) {
    val rules by space.rules.collectAsStateWithLifecycle()
    var chooses by rememberSaveable { mutableStateOf(false) }
    val choices = KEPT_DAYS.map { Choice(it, keptDays(it)) }
    Column(Modifier.padding(bottom = 16.dp), Arrangement.spacedBy(16.dp)) {
        Readable {
            Text(
                stringResource(text),
                Modifier.fillMaxWidth().padding(horizontal = 20.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        RowGroup {
            GroupRow(stringResource(R.string.space_keep_new), summary = keptDays(rules.keepDays), leadsOn = false) {
                chooses = true
            }
            SwitchRow(
                stringResource(R.string.space_keep_favourites),
                rules.keepFavourites,
                summary = stringResource(R.string.space_keep_favourites_text),
            ) { space.setRules(rules.copy(keepFavourites = it)) }
        }
    }
    if (chooses) {
        ChoiceDialog(
            stringResource(R.string.space_keep_new),
            choices,
            rules.keepDays,
            onChoose = { space.setRules(rules.copy(keepDays = it)) },
            onDismiss = { chooses = false },
        )
    }
}

@Composable
private fun keptDays(days: Int?): String =
    if (days == null) {
        stringResource(R.string.space_keep_nothing)
    } else {
        pluralStringResource(R.plurals.space_keep_days, days, days)
    }

/** Without a full view the app could not tell what belongs together, and without places not what the files are. */
@Composable
private fun NoAccess(onBack: () -> Unit) {
    val context = LocalContext.current
    var blocked by rememberSaveable { mutableStateOf(false) }
    val request = rememberPermissionRequest(mediaPermissions) { mayAskAgain -> blocked = !mayAskAgain }
    val scroll = rememberScrollState()
    Page(stringResource(R.string.space_title), scroll.pageScroll(), onBack = onBack) { covered ->
        Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(covered)) {
            AttentionCard(
                R.drawable.lucide_images,
                stringResource(R.string.space_access_title),
                stringResource(R.string.space_access_text),
            ) {
                if (blocked) {
                    AllowButton(R.string.backup_open_settings, context::openAppSettings)
                } else {
                    AllowButton(onClick = request)
                }
            }
        }
    }
}

@Composable
private fun Checking(
    state: SpaceState.Checking,
    labels: Labels,
    onCancel: () -> Unit,
) {
    BackHandler(onBack = onCancel)
    Form(stringResource(R.string.space_checking), onCancel) {
        Explained(R.string.space_checking_text)
        LinearProgressIndicator(
            progress = { if (state.all == 0L) 0f else state.done.toFloat() / state.all },
            modifier = Modifier.fillMaxWidth(),
        )
        Text(
            stringResource(R.string.space_checking_progress, labels.bytes(state.done), labels.bytes(state.all)),
            style = MaterialTheme.typography.bodyLarge,
        )
        OutlinedButton(onCancel, Modifier.fillMaxWidth()) { Text(stringResource(R.string.cancel)) }
    }
}

/** Not everything can go after all. */
@Composable
private fun Checked(
    state: SpaceState.Checked,
    labels: Labels,
    onProceed: () -> Unit,
    onCancel: () -> Unit,
) {
    BackHandler(onBack = onCancel)
    Form(stringResource(R.string.space_checked), onCancel) {
        Column(Modifier.announced(), Arrangement.spacedBy(12.dp)) {
            Stays.entries.forEach { why ->
                state.staying[why]?.let { Text(staying(why, it, labels), style = MaterialTheme.typography.bodyLarge) }
            }
            Text(
                if (state.ready.files == 0) {
                    stringResource(R.string.space_checked_none)
                } else {
                    stringResource(R.string.space_checked_ready, described(state.ready, labels))
                },
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        if (state.ready.files > 0) {
            MainButton(stringResource(R.string.space_free_up, labels.bytes(state.ready.bytes)), onClick = onProceed)
        }
        OutlinedButton(onCancel, Modifier.fillMaxWidth()) {
            Text(stringResource(if (state.ready.files > 0) R.string.cancel else R.string.back))
        }
    }
}

@Composable
private fun Explained(text: Int) {
    EleaIcon(R.drawable.lucide_smartphone, null, size = 40.dp, tint = MaterialTheme.colorScheme.primary)
    Text(
        stringResource(text),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyLarge,
    )
}

private fun staying(
    why: Stays,
    count: Int,
    labels: Labels,
): String =
    labels.count(
        when (why) {
            Stays.CHANGED -> R.plurals.space_stays_changed
            Stays.UNREADABLE -> R.plurals.space_stays_unreadable
            Stays.NOT_SAFE -> R.plurals.space_stays_not_safe
        },
        count,
    )

/** How many photos and videos [amount] is, and of how many files where that is more. */
@Composable
internal fun described(
    amount: Amount,
    labels: Labels,
): String {
    val counted = counted(amount.photos, amount.videos)
    return if (amount.files > amount.photos + amount.videos) {
        labels.count(R.plurals.space_files, amount.files, counted)
    } else {
        counted
    }
}

internal fun outcomeTitle(done: SpaceState.Done): Int =
    if (done.removed.files > 0) R.string.space_done else R.string.space_done_nothing

/** What was really removed and why not more. */
@Composable
internal fun outcome(
    done: SpaceState.Done,
    labels: Labels,
): String =
    listOfNotNull(
        when {
            done.removed.files == 0 -> {
                null
            }

            else -> {
                stringResource(
                    R.string.space_done_removed,
                    described(done.removed, labels),
                    labels.bytes(done.removed.bytes),
                )
            }
        },
        when (done.problem) {
            SpaceProblem.OFFLINE -> stringResource(R.string.space_offline)
            SpaceProblem.SERVER -> stringResource(R.string.space_server)
            SpaceProblem.OLD_SERVER -> stringResource(R.string.space_old_server)
            SpaceProblem.ACCESS -> stringResource(R.string.space_access_text)
            null -> null
        },
        stringResource(
            when {
                done.removed.files == 0 -> R.string.space_done_all_stay
                done.removed.files < done.planned.files -> R.string.space_done_rest_stays
                else -> R.string.space_done_in_library
            },
        ),
    ).joinToString(" ")
