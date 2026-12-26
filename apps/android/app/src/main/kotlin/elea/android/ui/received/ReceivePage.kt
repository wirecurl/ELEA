package elea.android.ui.received

import androidx.annotation.PluralsRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.EleaApp
import elea.android.MainActivity
import elea.android.R
import elea.android.ui.WithLibrary
import elea.android.ui.albums.AlbumPicker
import elea.android.ui.backup.AllowButton
import elea.android.ui.backup.AttentionCard
import elea.android.ui.backup.StepPage
import elea.android.ui.backup.counted
import elea.android.ui.backup.granted
import elea.android.ui.backup.label
import elea.android.ui.backup.locationPermissions
import elea.android.ui.backup.openAppSettings
import elea.android.ui.backup.rememberOnResume
import elea.android.ui.backup.rememberPermissionRequest
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceDialog
import elea.android.ui.components.Form
import elea.android.ui.components.GlassGround
import elea.android.ui.components.GroupRow
import elea.android.ui.components.MainButton
import elea.android.ui.components.Page
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.announced
import elea.android.ui.components.pageScroll
import elea.android.ui.lock.Locked
import elea.android.ui.photos.Labels
import elea.android.ui.photos.rememberLabels
import elea.backup.Backup
import elea.backup.Taken
import elea.backup.Waiting
import elea.core.SessionState
import elea.media.MediaKind
import elea.store.Album
import elea.store.Library
import kotlinx.coroutines.flow.combine

/** Takes what another app [handed] over into the library of who is signed in. */
@Composable
internal fun ReceiveRoot(
    app: EleaApp,
    handed: Handover,
    onClose: () -> Unit,
) {
    val session by app.session.state.collectAsStateWithLifecycle()
    GlassGround {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            when (val state = session) {
                SessionState.Starting -> {
                    Box(Modifier.fillMaxSize())
                }

                SessionState.SignedOut, is SessionState.Expired -> {
                    SignedOut(onClose)
                }

                is SessionState.SignedIn -> {
                    WithLibrary(app, state) { library ->
                        val receiving =
                            viewModel(key = library.userId) { Receiving(handed.files, intakeOf(app.backup, library)) }
                        Locked(app.lock) {
                            ReceivePage(receiving, app.backup, library, handed.fromMediaStore, onClose)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SignedOut(onClose: () -> Unit) {
    val context = LocalContext.current
    val name = stringResource(R.string.app_name)
    StepPage(
        stringResource(R.string.receive_signed_out),
        R.drawable.lucide_user,
        stringResource(R.string.receive_signed_out_text, name),
        confirm = stringResource(R.string.receive_open, name),
        onConfirm = { context.startActivity(MainActivity.front(context)) },
        onBack = onClose,
    )
}

@Composable
private fun ReceivePage(
    receiving: Receiving,
    backup: Backup,
    library: Library,
    fromMediaStore: Boolean,
    onClose: () -> Unit,
) {
    val labels = rememberLabels()
    val state = receiving.state
    // Android may end the process while the page still says what was sent. It must not begin anew then.
    var sent by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(state) {
        if (state is Receiving.State.Sent) {
            sent = true
        } else if (sent) {
            onClose()
        }
    }
    when (state) {
        is Receiving.State.Copying -> {
            Copying(state, labels, onClose)
        }

        is Receiving.State.Ready -> {
            Ready(receiving, state, library, labels, fromMediaStore, onClose)
        }

        Receiving.State.Sending -> {
            Form(title(), onClose) {
                MainButton(stringResource(R.string.album_add), busy = true) {}
            }
        }

        is Receiving.State.Sent -> {
            Sent(state, backup, onClose)
        }
    }
}

@Composable
private fun title() = stringResource(R.string.receive_title, stringResource(R.string.app_name))

@Composable
private fun Copying(
    state: Receiving.State.Copying,
    labels: Labels,
    onCancel: () -> Unit,
) = Form(title(), onCancel) {
    Explanation(stringResource(R.string.receive_copying))
    if (state.files > 1) {
        LinearProgressIndicator(
            progress = { (state.file - 1f) / state.files },
            modifier = Modifier.fillMaxWidth(),
        )
        Text(
            stringResource(R.string.receive_copying_progress, labels.number(state.file), labels.number(state.files)),
            style = MaterialTheme.typography.bodyLarge,
        )
    } else {
        LinearProgressIndicator(Modifier.fillMaxWidth())
    }
    SecondButton(stringResource(R.string.cancel), onCancel)
}

@Composable
private fun Ready(
    receiving: Receiving,
    state: Receiving.State.Ready,
    library: Library,
    labels: Labels,
    fromMediaStore: Boolean,
    onClose: () -> Unit,
) {
    val hasShared by library.hasSharedLibrary.collectAsStateWithLifecycle(false)
    val toShared = receiving.toShared && hasShared
    val photos = state.files.count { it.kind == MediaKind.PHOTO }
    val usable = state.files.isNotEmpty() || state.known.isNotEmpty()
    val scroll = rememberScrollState()
    Page(title(), scroll.pageScroll(), onBack = onClose) { covered ->
        Column(
            Modifier.fillMaxSize().verticalScroll(scroll).padding(covered),
            Arrangement.spacedBy(16.dp),
        ) {
            if (state.files.isNotEmpty()) {
                Aside {
                    Text(
                        stringResource(
                            R.string.receive_amount,
                            counted(photos, state.files.size - photos),
                            labels.bytes(state.files.sumOf { it.size }),
                        ),
                        style = MaterialTheme.typography.titleMedium,
                    )
                }
            }
            Notes(state, labels)
            if (fromMediaStore && photos > 0) PlacesCard(receiving::again)
            if (usable) {
                RowGroup {
                    if (hasShared) LibraryRow(toShared) { receiving.toShared = it }
                    AlbumsRow(receiving, library, labels)
                }
            }
            Aside {
                if (receiving.failed) {
                    Text(
                        stringResource(R.string.receive_failed),
                        Modifier.announced(),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodyLarge,
                    )
                }
                if (usable) {
                    MainButton(
                        stringResource(R.string.album_add),
                        enabled = state.canSend(toShared, receiving.albums.isNotEmpty()),
                    ) { receiving.send(toShared) }
                } else {
                    MainButton(stringResource(R.string.viewer_close), onClick = onClose)
                }
            }
        }
    }
}

/** Set in from the sides as the text of the rows is not. */
@Composable
private fun Aside(content: @Composable () -> Unit) =
    Readable {
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp), Arrangement.spacedBy(12.dp)) { content() }
    }

/** What of the files is not uploaded, and why. */
@Composable
private fun Notes(
    state: Receiving.State.Ready,
    labels: Labels,
) {
    val notes =
        buildList {
            fun note(
                @PluralsRes text: Int,
                count: Int,
            ) {
                if (count > 0) add(labels.count(text, count))
            }
            note(R.plurals.receive_known, state.known.size)
            note(R.plurals.receive_trashed, state.trashed)
            note(R.plurals.receive_not_media, state.refused[Taken.Refused.NOT_MEDIA] ?: 0)
            note(R.plurals.receive_unreadable, state.refused[Taken.Refused.UNREADABLE] ?: 0)
            note(R.plurals.receive_no_space, state.refused[Taken.Refused.NO_SPACE] ?: 0)
            if (isEmpty() && state.files.isEmpty()) add(stringResource(R.string.receive_nothing))
        }
    if (notes.isEmpty()) return
    RowGroup { notes.forEach { GroupRow(it, icon = R.drawable.lucide_info) } }
}

/** Android leaves the place out of photos it hands over unless the user allows the app to read it. */
@Composable
private fun PlacesCard(onAllowed: () -> Unit) {
    val context = LocalContext.current
    var blocked by rememberSaveable { mutableStateOf(false) }
    var lacked by rememberSaveable { mutableStateOf(false) }
    val allowed = rememberOnResume { it.granted(locationPermissions) }
    val request = rememberPermissionRequest(locationPermissions) { mayAskAgain -> blocked = !mayAskAgain }
    LaunchedEffect(allowed) {
        if (allowed && lacked) onAllowed()
        lacked = !allowed
    }
    if (allowed) return
    AttentionCard(
        R.drawable.lucide_map_pin,
        stringResource(R.string.backup_places_missing_title),
        stringResource(R.string.receive_places_text),
    ) {
        if (blocked) {
            AllowButton(R.string.backup_open_settings, context::openAppSettings)
        } else {
            AllowButton(onClick = request)
        }
    }
}

@Composable
private fun LibraryRow(
    toShared: Boolean,
    onChoose: (Boolean) -> Unit,
) {
    var chooses by rememberSaveable { mutableStateOf(false) }
    val choices =
        listOf(
            Choice(false, stringResource(R.string.library_personal)),
            Choice(true, stringResource(R.string.library_shared)),
        )
    GroupRow(
        stringResource(R.string.info_library),
        icon = R.drawable.lucide_layers,
        summary = choices.first { it.value == toShared }.label,
        leadsOn = false,
    ) { chooses = true }
    if (chooses) {
        ChoiceDialog(stringResource(R.string.info_library), choices, toShared, onChoose, { chooses = false })
    }
}

@Composable
private fun AlbumsRow(
    receiving: Receiving,
    library: Library,
    labels: Labels,
) {
    var picks by rememberSaveable { mutableStateOf(false) }
    val stored by remember(library) { library.albums() }.collectAsStateWithLifecycle(null)
    val read = stored ?: return
    val made = receiving.made.map { Album(it.album, it.name, count = 0, cover = null) }
    val albums = made + read.filter(Album::takesPhotos)
    val chosen = albums.filter { it.id in receiving.albums }
    GroupRow(
        stringResource(R.string.albums),
        icon = R.drawable.lucide_square_library,
        summary =
            if (chosen.isEmpty()) {
                stringResource(R.string.receive_no_album)
            } else {
                labels
                    .list(chosen.map { it.name })
            },
        leadsOn = false,
    ) { picks = true }
    if (picks) {
        AlbumPicker(
            albums,
            chosen.map { it.id },
            confirm = stringResource(R.string.done),
            confirmNew = stringResource(R.string.album_create),
            mayBeNone = true,
            onChoose = { new, ids ->
                receiving.choose(new, ids)
                picks = false
            },
            onDismiss = { picks = false },
        )
    }
}

/** What became of it, up to its arrival on the server while the page is open. */
@Composable
private fun Sent(
    state: Receiving.State.Sent,
    backup: Backup,
    onClose: () -> Unit,
) {
    val context = LocalContext.current
    val name = stringResource(R.string.app_name)
    val progress by remember(backup, state) {
        combine(backup.status, backup.refusedShares) { status, refused ->
            Progress(status.sharedLeft, status.waiting, isRefused = !state.refusedBefore.containsAll(refused))
        }
    }.collectAsStateWithLifecycle(null)
    val shown = if (state.uploads) progress ?: return else Progress(left = 0, waiting = null, isRefused = false)
    val title =
        when {
            shown.left > 0 -> R.string.receive_sent
            shown.isRefused -> R.string.receive_done_except
            else -> R.string.receive_done
        }
    Form(stringResource(title), onClose) {
        Column(Modifier.announced(), Arrangement.spacedBy(12.dp)) {
            if (shown.left > 0) {
                shown.waiting?.let { Text(stringResource(it.label), style = MaterialTheme.typography.titleMedium) }
                Explanation(stringResource(R.string.receive_sent_text))
            } else if (!shown.isRefused) {
                Explanation(stringResource(R.string.receive_done_text))
            }
            if (shown.isRefused) Problem(stringResource(R.string.receive_refused, name))
            if (!state.whole) Problem(stringResource(R.string.receive_not_whole))
        }
        MainButton(stringResource(R.string.done), onClick = onClose)
        SecondButton(stringResource(R.string.receive_open, name)) {
            context.startActivity(MainActivity.front(context))
            onClose()
        }
    }
}

/** How the upload of everything shared is doing. */
private data class Progress(
    val left: Int,
    val waiting: Waiting?,
    /** Whether the server refused some of what was sent here. */
    val isRefused: Boolean,
)

@Composable
private fun Explanation(text: String) =
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)

@Composable
private fun Problem(text: String) =
    Text(text, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyLarge)

@Composable
private fun SecondButton(
    text: String,
    onClick: () -> Unit,
) = OutlinedButton(onClick, Modifier.fillMaxWidth().heightIn(min = 52.dp)) { Text(text) }
