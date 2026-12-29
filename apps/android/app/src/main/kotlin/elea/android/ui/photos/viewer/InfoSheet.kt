package elea.android.ui.photos.viewer

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.backup.LocalBackup
import elea.android.ui.backup.unsavedText
import elea.android.ui.components.IconAction
import elea.android.ui.components.Stars
import elea.android.ui.corrections.CorrectionEdits
import elea.android.ui.corrections.CorrectionQuestion
import elea.android.ui.corrections.formatOffset
import elea.android.ui.corrections.label
import elea.android.ui.corrections.locationInFile
import elea.android.ui.corrections.noLocation
import elea.android.ui.corrections.positionOf
import elea.android.ui.corrections.rememberMetadata
import elea.android.ui.corrections.timeInFile
import elea.android.ui.people.OnPhoto
import elea.android.ui.people.PeopleEdits
import elea.android.ui.people.PeopleInPhoto
import elea.android.ui.photos.Labels
import elea.android.ui.photos.formatDuration
import elea.android.ui.search.LocalFindKeyword
import elea.media.MediaKind
import elea.media.MediaStoreIndex
import elea.media.PhotoDetails
import elea.store.Asset
import elea.store.Camera
import elea.store.CaptureSource
import elea.store.Coordinates
import elea.store.EditState
import elea.store.Library
import elea.store.Metadata
import elea.store.PhoneFile
import elea.store.PhotoContent
import elea.store.PhotoLabels
import elea.store.Resource
import elea.store.Role
import elea.store.SharedPicture

/**
 * What is known of the photo or video shown. With [corrections] the user can change when and where it was taken and what
 * it was recognised as, and with [onPhoto] whose faces are where. [onResetEdit] takes back how the photo was edited.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun InfoSheet(
    subject: Subject,
    library: Library,
    labels: Labels,
    messages: SnackbarHostState,
    edits: PeopleEdits,
    corrections: CorrectionEdits?,
    onPhoto: OnPhoto?,
    onResetEdit: (() -> Unit)?,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismiss, containerColor = MaterialTheme.colorScheme.surfaceContainer) {
        Box {
            Column(
                Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 24.dp),
                Arrangement.spacedBy(16.dp),
            ) {
                Text(
                    stringResource(R.string.viewer_info),
                    Modifier.semantics { heading() },
                    style = MaterialTheme.typography.titleLarge,
                )
                when (subject) {
                    is Subject.OnServer -> {
                        AssetInfo(
                            subject.asset,
                            library,
                            labels,
                            edits,
                            corrections,
                            onPhoto,
                            onResetEdit,
                        )
                    }

                    is Subject.OnPhone -> {
                        FileInfo(subject.file, labels)
                    }

                    is Subject.InAlbum -> {
                        SharedInfo(subject.picture, labels)
                    }
                }
            }
            // The sheet covers those of the page, and with them that a caption was refused. Its own foot may be out of view.
            SnackbarHost(messages, Modifier.align(Alignment.TopCenter))
        }
    }
}

/** When, where and with what an asset was taken, which library it is in, and its files. */
@Composable
private fun AssetInfo(
    asset: Asset,
    library: Library,
    labels: Labels,
    edits: PeopleEdits,
    corrections: CorrectionEdits?,
    onPhoto: OnPhoto?,
    onResetEdit: (() -> Unit)?,
) {
    val metadata by rememberMetadata(
        library,
        asset.key,
        asset.takenAt,
        asset.offsetSeconds,
        asset.isTimeQueued,
        asset.place,
        asset.queuedLocation,
        corrections?.said,
    )
    Caption(asset, library, labels)
    PeopleInPhoto(asset, library, metadata?.faces.orEmpty(), edits, onPhoto)
    Taken(asset, metadata, labels, corrections)
    metadata?.camera?.let { CameraEntry(it) }
    Dimensions(asset.width, asset.height)
    Location(asset, metadata, labels, corrections)
    asset.labels?.let { PhotoLabelsEntry(asset.key, it, library, labels, canChange = corrections != null) }
    asset.contents?.let { Contents(asset.key, it, labels, corrections) }
    EditEntry(asset, onResetEdit)
    TrimEntry(asset, labels, onResetEdit)
    LibraryEntry(asset)
    Entry(R.string.info_files) { asset.resources.forEach { File(it, labels) } }
}

/** The same of a file that is only on the phone, from the file itself. */
@Composable
private fun FileInfo(
    file: PhoneFile,
    labels: Labels,
) {
    val context = LocalContext.current.applicationContext
    val details by produceState<PhotoDetails?>(null, file) {
        if (file.kind == MediaKind.PHOTO) value = MediaStoreIndex(context).details(file.media)
    }
    Text(unsavedText(LocalBackup.current, file.media), style = MaterialTheme.typography.bodyLarge)
    Entry(R.string.info_taken) {
        Text(labels.moment(file.takenAt))
        Detail(stringResource(R.string.correct_not_backed_up))
    }
    details?.let { CameraEntry(Camera(it.make, it.model, it.lens)) }
    Dimensions(file.width, file.height)
    file.durationMs?.let { Entry(R.string.info_duration) { Text(formatDuration(it)) } }
    details?.coordinates?.let {
        Entry(R.string.info_location) { Text(labels.coordinates(it.latitude, it.longitude)) }
    }
    Entry(R.string.info_file) {
        Text(file.name)
        Detail(listOf(file.folder.trimEnd('/'), labels.bytes(file.size)).joinToString(" · "))
    }
}

/** The little there is to know of a [picture] somebody else shows through an album. */
@Composable
private fun SharedInfo(
    picture: SharedPicture,
    labels: Labels,
) {
    Entry(R.string.info_taken) {
        Text(picture.takenAt?.let(labels::moment) ?: stringResource(R.string.info_no_capture_time))
        picture.entry.addedBy?.let { Detail(stringResource(R.string.info_contributor, it)) }
    }
    Dimensions(picture.width, picture.height)
    if (picture.isVideo) {
        picture.durationMs?.let { Entry(R.string.info_duration) { Text(formatDuration(it)) } }
    }
    Detail(stringResource(R.string.info_shared))
}

private val PhotoDetails.coordinates: Coordinates?
    get() {
        val (latitude, longitude) = (latitude ?: return null) to (longitude ?: return null)
        return Coordinates(latitude, longitude)
    }

@Composable
private fun Taken(
    asset: Asset,
    metadata: Metadata?,
    labels: Labels,
    corrections: CorrectionEdits?,
) = Correctable(
    R.string.action_correct_time,
    corrections?.let { { it.ask(CorrectionQuestion.Time(longArrayOf(asset.key))) } },
) {
    val correction = metadata?.captureCorrection
    // Only the server knows whether it is what the file says.
    val isOfFile = metadata != null && correction == null && !asset.isTimeQueued
    Entry(R.string.info_taken) {
        val source =
            when (asset.source) {
                CaptureSource.OFFSET -> {
                    R.string.capture_source_offset.takeIf { isOfFile }
                }

                CaptureSource.LOCAL -> {
                    if (isOfFile) R.string.capture_source_local else R.string.correct_time_zone_lacking
                }

                CaptureSource.GPS -> {
                    R.string.capture_source_gps
                }

                CaptureSource.CLIENT -> {
                    R.string.capture_source_client
                }

                null -> {
                    null
                }
            }
        if (asset.source == null) {
            Text(stringResource(R.string.info_no_capture_time))
            Detail(stringResource(R.string.info_added, labels.moment(asset.takenAt)))
        } else {
            Text(labels.moment(asset.takenAt))
            val about = listOfNotNull(asset.offsetSeconds?.let(::formatOffset), source?.let { stringResource(it) })
            if (about.isNotEmpty()) Detail(about.joinToString(" · "))
        }
        when {
            asset.isTimeQueued -> Detail(stringResource(R.string.correct_waits))
            correction != null -> Detail(timeInFile(correction.original?.moment, labels))
        }
    }
    if (corrections != null && correction != null && !asset.isTimeQueued) {
        ResetButton(corrections) { corrections.resetTime(longArrayOf(asset.key)) }
    }
}

@Composable
private fun CameraEntry(camera: Camera) {
    val name = cameraName(camera.make, camera.model)
    if (name == null && camera.lens == null) return
    Entry(R.string.info_camera) {
        name?.let { Text(it) }
        camera.lens?.let { Detail(it) }
    }
}

@Composable
private fun Dimensions(
    width: Int?,
    height: Int?,
) {
    val pixels = pixels(width, height) ?: return
    Entry(R.string.info_dimensions) { Text(pixels) }
}

@Composable
private fun Location(
    asset: Asset,
    metadata: Metadata?,
    labels: Labels,
    corrections: CorrectionEdits?,
) = Correctable(
    R.string.action_correct_location,
    corrections?.let { { it.ask(CorrectionQuestion.Location(longArrayOf(asset.key))) } },
) {
    val correction = metadata?.locationCorrection
    val isQueued = asset.queuedLocation != null
    val position = positionOf(asset, metadata)
    Entry(R.string.info_location) {
        val coordinates = position?.let { labels.coordinates(it.latitude, it.longitude) }
        val place = asset.place?.let(labels::place)
        Text(place ?: coordinates ?: noLocation(asset, metadata))
        if (place != null && coordinates != null) Detail(coordinates)
        when {
            isQueued && asset.place == null && position != null -> {
                Detail(
                    listOf(R.string.correct_waits, R.string.correct_location_unnamed)
                        .map { stringResource(it) }
                        .joinToString(" "),
                )
            }

            isQueued -> {
                Detail(stringResource(R.string.correct_waits))
            }

            correction != null -> {
                Detail(locationInFile(correction.original, labels))
            }
        }
    }
    if (corrections != null && correction != null && !isQueued) {
        ResetButton(corrections) { corrections.resetLocation(longArrayOf(asset.key)) }
    }
}

@Composable
private fun PhotoLabelsEntry(
    key: Long,
    shown: PhotoLabels,
    library: Library,
    labels: Labels,
    canChange: Boolean,
) {
    var edits by rememberSaveable(key) { mutableStateOf(false) }
    Correctable(R.string.labels_edit, { edits = true }.takeIf { canChange }) {
        Entry(R.string.info_labels) {
            if (shown.isEmpty) Text(stringResource(R.string.info_nothing))
            shown.stars?.let { Stars(it, labels) }
            if (shown.keywords.isNotEmpty()) Text(keywordsText(shown.keywords))
        }
    }
    if (edits) PhotoLabelsDialog(key, shown, library, labels, onDismiss = { edits = false })
}

/** The [keywords], each of which leads to the photos that have it. */
@Composable
private fun keywordsText(keywords: List<String>): AnnotatedString {
    val find = LocalFindKeyword.current
    val styles = TextLinkStyles(SpanStyle(textDecoration = TextDecoration.Underline))
    return buildAnnotatedString {
        keywords.forEachIndexed { index, keyword ->
            if (index > 0) append(", ")
            if (find == null) {
                append(keyword)
            } else {
                withLink(LinkAnnotation.Clickable(keyword, styles) { find(keyword) }) { append(keyword) }
            }
        }
    }
}

@Composable
private fun Contents(
    key: Long,
    contents: Set<PhotoContent>,
    labels: Labels,
    corrections: CorrectionEdits?,
) = Correctable(
    R.string.action_correct_content,
    corrections?.let { { it.ask(CorrectionQuestion.Contents(key)) } },
) {
    Entry(R.string.info_recognised) {
        val shown = PhotoContent.entries.filter { it in contents }.map { stringResource(it.label) }
        Text(if (shown.isEmpty()) stringResource(R.string.info_nothing) else labels.list(shown))
    }
}

/** An entry with a button, called [label], that opens what corrects it; without one as long as [onCorrect] is null. */
@Composable
private fun Correctable(
    @StringRes label: Int,
    onCorrect: (() -> Unit)?,
    entry: @Composable ColumnScope.() -> Unit,
) = Row {
    Column(Modifier.weight(1f), content = entry)
    if (onCorrect != null) IconAction(R.drawable.lucide_pencil, stringResource(label), onClick = onCorrect)
}

@Composable
private fun ResetButton(
    corrections: CorrectionEdits,
    onClick: () -> Unit,
) = TextButton(onClick, enabled = !corrections.busy, contentPadding = PaddingValues(horizontal = 0.dp)) {
    Text(stringResource(R.string.correct_reset))
}

/** How it comes that the photo looks other than its file, or does not yet. */
@Composable
private fun EditEntry(
    asset: Asset,
    onReset: (() -> Unit)?,
) {
    val edit = asset.edit ?: return
    Column {
        Entry(R.string.info_edit) {
            Text(
                stringResource(
                    when {
                        asset.lacksLight -> R.string.info_edit_redrawn_plain
                        asset.isRedrawn -> R.string.info_edit_redrawn
                        edit.state == EditState.PENDING -> R.string.info_edit_pending
                        edit.state == EditState.FAILED -> R.string.info_edit_failed
                        else -> R.string.info_edit_ready
                    },
                ),
            )
        }
        if (onReset != null) {
            TextButton(onReset, contentPadding = PaddingValues(horizontal = 0.dp)) {
                Text(stringResource(R.string.action_reset_edit))
            }
        }
    }
}

/** Which part of the video shows, and what is with that on the server. */
@Composable
private fun TrimEntry(
    asset: Asset,
    labels: Labels,
    onReset: (() -> Unit)?,
) {
    val trim = asset.trim ?: return
    val (start, end) = labels.exactTime(trim.part.startMs) to labels.exactTime(trim.part.endMs)
    Column {
        Entry(R.string.info_trim) {
            Text(
                stringResource(R.string.info_trim_part, start, end, labels.exactTime(asset.wholeMs ?: trim.part.endMs)),
            )
            Text(
                stringResource(
                    when (trim.state) {
                        EditState.PENDING -> R.string.info_trim_pending
                        EditState.READY -> R.string.info_trim_ready
                        EditState.FAILED -> R.string.info_trim_failed
                    },
                ),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        if (onReset != null) {
            TextButton(onReset, contentPadding = PaddingValues(horizontal = 0.dp)) {
                Text(stringResource(R.string.action_reset_edit))
            }
        }
    }
}

@Composable
private fun LibraryEntry(asset: Asset) {
    Entry(R.string.info_library) {
        Text(
            when {
                !asset.isShared -> stringResource(R.string.library_personal)
                else -> asset.libraryName ?: stringResource(R.string.library_shared)
            },
        )
        // Of the user's own photos in their own library it goes without saying.
        if (asset.isShared && asset.isOwn) {
            Detail(stringResource(R.string.info_contributor_you))
        } else if (!asset.isOwn) {
            asset.contributor?.let { Detail(stringResource(R.string.info_contributor, it)) }
        }
    }
}

@Composable
private fun File(
    file: Resource,
    labels: Labels,
) {
    val role = file.role?.let { stringResource(it.label) }
    Column {
        Text(file.name ?: role ?: stringResource(R.string.role_unknown))
        Detail(listOfNotNull(role, labels.bytes(file.size), pixels(file.width, file.height)).joinToString(" · "))
    }
}

@Composable
private fun pixels(
    width: Int?,
    height: Int?,
): String? = if (width != null && height != null) stringResource(R.string.info_pixels, "$width", "$height") else null

@Composable
private fun Entry(
    @StringRes term: Int,
    content: @Composable ColumnScope.() -> Unit,
) {
    // Read out as one.
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, Arrangement.spacedBy(2.dp)) {
        Text(
            stringResource(term),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelMedium,
        )
        content()
    }
}

@Composable
private fun Detail(text: String) {
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
}

private val Role.label: Int
    @StringRes
    get() =
        when (this) {
            Role.PHOTO -> R.string.role_photo
            Role.VIDEO -> R.string.role_video
            Role.AUDIO -> R.string.role_audio
            Role.ALTERNATE_PHOTO -> R.string.role_alternate_photo
            Role.FULL_SIZE_PHOTO -> R.string.role_full_size_photo
            Role.FULL_SIZE_VIDEO -> R.string.role_full_size_video
            Role.PAIRED_VIDEO -> R.string.role_paired_video
            Role.FULL_SIZE_PAIRED_VIDEO -> R.string.role_full_size_paired_video
            Role.ADJUSTMENT_DATA -> R.string.role_adjustment_data
            Role.ADJUSTMENT_BASE_PHOTO -> R.string.role_adjustment_base_photo
            Role.ADJUSTMENT_BASE_VIDEO -> R.string.role_adjustment_base_video
            Role.ADJUSTMENT_BASE_PAIRED_VIDEO -> R.string.role_adjustment_base_paired_video
            Role.PHOTO_PROXY -> R.string.role_photo_proxy
            Role.SIDECAR -> R.string.role_sidecar
        }

/** The camera as people call it: the model alone when it already names the maker. */
internal fun cameraName(
    make: String?,
    model: String?,
): String? =
    when {
        make == null || model == null -> model ?: make
        model.startsWith(make, ignoreCase = true) -> model
        else -> "$make $model"
    }
