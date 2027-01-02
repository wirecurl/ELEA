package elea.android.ui.photos.edit

import android.content.Context
import android.graphics.Bitmap
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.ScrollingTabs
import elea.android.ui.components.TabBar
import elea.android.ui.components.TabItem
import elea.android.ui.components.TabRoom
import elea.android.ui.components.glassSource
import elea.android.ui.components.railHeightOf
import elea.android.ui.components.tabRoomIn
import elea.android.ui.photos.ItemText
import elea.android.ui.photos.Labels
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.showEach
import elea.android.ui.photos.uneditedOf
import elea.android.ui.photos.versions.KeptVersions
import elea.android.ui.photos.versions.SaveVersionDialog
import elea.android.ui.theme.Motion
import elea.core.ApiException
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Retouch
import elea.core.TintRange
import elea.core.photoSizeOf
import elea.engine.Balance
import elea.engine.Base
import elea.engine.Colour
import elea.engine.PhotoDraft
import elea.engine.RangePart
import elea.engine.Setting
import elea.engine.Unpicked
import elea.store.Asset
import elea.store.EVERYONE_SINCE
import elea.store.EYES_SINCE
import elea.store.EditState
import elea.store.FINDS_PERSONS
import elea.store.FINDS_SKY
import elea.store.Library
import elea.store.MASKS_SINCE
import elea.store.MASK_COLOURS_SINCE
import elea.store.MASK_SHAPES_SINCE
import elea.store.PERSONS_SINCE
import elea.store.PERSPECTIVE_SINCE
import elea.store.RETOUCH_SINCE
import elea.store.Resource
import elea.store.SKY_SINCE
import elea.store.VERSIONS_SINCE
import elea.store.VersionNames
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlin.math.max

/** The controls stand beside the photo where there is less height than this for both, or more width than height. */
internal val Tall = 480.dp

internal val SidePanel = 380.dp

/** What the bar of tabs leaves free on both sides. */
private val TabMargin = 8.dp

/** From this height on the panel has room for several rows of looks. */
internal val HighPanel = 420.dp

/** Changes how the photo of [asset] is shown, over everything else, until [onClose]. */
@Composable
internal fun PhotoEditor(
    asset: Asset,
    library: Library,
    edits: PhotoEdits,
    labels: Labels,
    onClose: () -> Unit,
) {
    val edit = asset.edit
    if (edit != null && !edit.isKnown) return UnknownEdit(onReset = { edits.reset(longArrayOf(asset.key)) }, onClose)
    var attempt by remember { mutableIntStateOf(0) }
    val context = LocalContext.current.applicationContext
    // The photo stays on the screen while the phone is turned.
    var source by retain(asset.key) { mutableStateOf<Source>(Source.Loading) }
    LaunchedEffect(asset.key, attempt) {
        if (source is Source.Ready) return@LaunchedEffect
        source = Source.Loading
        source = sourceOf(context, library, asset)
    }
    EditorFrame(stringResource(R.string.edit_title)) { onBack ->
        when (val photo = source) {
            is Source.Ready -> {
                val state = rememberEditorState(asset, photo, library)
                val masks = rememberSaveable(asset.key, saver = MaskTool.saver(state)) { MaskTool(state) }
                val spots = rememberSaveable(asset.key, saver = SpotTool.saver(state)) { SpotTool(state) }
                LaunchedEffect(photo, spots) { spots.search { photo.image.toFinder(photo.size) } }
                val eyes = rememberSaveable(asset.key, saver = EyeTool.saver(state)) { EyeTool(state) }
                val white = remember(state) { PhotoPicker(state::balance) }
                LaunchedEffect(photo, white) { white.follow { photo.retouched.whiteAt(it, state.base) } }
                val ranges = rememberRangeTool(state)
                LaunchedEffect(photo, ranges) { ranges.follow { at, colour -> photo.retouched.rangesAt(at, colour) } }
                val zoom = rememberSaveable(asset.key, saver = StageZoom.Saver) { StageZoom() }
                val magnifier = rememberMagnifier(state, zoom)
                val darkroom = rememberDarkroom(photo, state, library, asset.key, masks::area, magnifier::excerpt)
                val tint = remember(masks) { PhotoPicker(masks::tint) }
                LaunchedEffect(photo, tint, darkroom) {
                    tint.follow { if (darkroom.canTint()) photo.retouched.tintAt(it) else Unpicked.TOO_LARGE }
                }
                val looks = rememberLooks(photo, state, library, asset.key)
                val presets = retain(library) { NewPresets(create = library.presets::create) }
                val small = with(LocalDensity.current) { HistoryTile.roundToPx() }
                val history =
                    remember(photo, state) {
                        EditHistory(state, LibraryHistory(library, asset.key), small) { photo.image.toPixels() }
                    }
                DisposableEffect(history) { onDispose(history::close) }
                LaunchedEffect(library) {
                    unlessRefused { library.serverEditing.refresh() }
                    unlessRefused { library.serverFinding.refresh() }
                }
                val editing by library.serverEditing.level.collectAsStateWithLifecycle()
                val finding by library.serverFinding.level.collectAsStateWithLifecycle()
                val isHeld = { state.isMoving || masks.isSizing || spots.isSizing }
                val finder = rememberPhotoFinder(library, asset.key)
                val search = rememberSubjectSearch(library, finder, state, masks) { state.isTouched || isHeld() }
                val offered = offeredBy(editing, finding, state.masks, LocalIsAdmin.current)
                val findsSky = editing >= SKY_SINCE && finding >= FINDS_SKY
                val persons =
                    PersonLevel(
                        isFound = editing >= PERSONS_SINCE && finding >= FINDS_PERSONS,
                        hasEveryone = editing >= EVERYONE_SINCE,
                    )
                val improvements =
                    rememberImprovements(library, asset.key, photo, state, finder, history, findsSky, persons)
                val choice by remember(search, masks, state) { derivedStateOf { choiceOf(search, masks, state) } }
                val desk =
                    Desk(
                        EditorTab.entries.filter { editing >= it.since },
                        detailOn(editing),
                        editing >= PERSPECTIVE_SINCE,
                        editing >= MASK_COLOURS_SINCE,
                        editing >= MASK_SHAPES_SINCE,
                        SubjectOffer(search, offered).takeIf { offered.isNotEmpty() },
                        choice,
                        photo,
                        state,
                        masks,
                        spots,
                        eyes.takeIf { editing >= EYES_SINCE },
                        magnifier,
                        white,
                        ranges,
                        tint,
                        darkroom,
                        looks,
                        improvements,
                        lackOf(editing, finding, LocalIsAdmin.current),
                        history,
                        presets,
                        KeptVersions(asset, edits).takeIf { editing >= VERSIONS_SINCE },
                        labels,
                    )
                FollowPhoto(asset, library, photo, state, zoom, magnifier, eyes, isHeld)
                FollowLight(asset, library, photo, state) { state.isTouched || isHeld() }
                Editor(
                    desk,
                    zoom,
                    edit?.state,
                    edits.isSaving,
                    onBack,
                    onClose,
                ) { names ->
                    state.end()
                    edits.save(asset.key, state.trail, names, darkroom.subjects)
                }
            }

            Source.Loading, Source.Missing -> {
                FollowBack(onBack, onClose)
                Absent(photo is Source.Missing, onRetry = { attempt += 1 }, onClose)
            }
        }
    }
    CloseOnceSaved(edits, onClose)
}

/**
 * Shows the [photo] with this [key] in the light and colour of the [state], and draws the [area] of a mask. An [excerpt]
 * of the photo it shows alike.
 */
@Composable
internal fun rememberDarkroom(
    photo: Source.Ready,
    state: EditorState,
    library: Library,
    key: Long,
    area: () -> MaskArea? = { null },
    excerpt: () -> Excerpt? = { null },
): Darkroom {
    // It outlasts the activity.
    val resources = LocalContext.current.applicationContext.resources
    val darkroom =
        retain(photo) {
            val table: FindTable = { sha256, fetch -> unlessRefused { library.presets.table(sha256, fetch) } }
            Darkroom(table, subjectsOf(library, key))
        }
    val isLive = retain { drawsLive(resources) }
    LaunchedEffect(darkroom, state) {
        snapshotFlow { (photo.refined ?: photo.retouched) to photo.light }.collectLatest { (negative, light) ->
            darkroom.develop(
                negative,
                { developerOf(negative, light, isLive, resources) },
                snapshotFlow { state.now.recipe },
                // The graphics chip takes the pixels of the photo anew with each frame.
                if (isLive) flowOf(null) else snapshotFlow { negative.closeUp },
                snapshotFlow(area),
                snapshotFlow(excerpt),
                untouched = negative.unrefined ?: negative,
            )
        }
    }
    return darkroom
}

/** What can be laid on the [photo] with this [key]. */
@Composable
internal fun rememberLooks(
    photo: Source.Ready,
    state: EditorState,
    library: Library,
    key: Long,
): Looks {
    val side = with(LocalDensity.current) { TileSide.roundToPx() }
    val looks =
        remember(photo, state) { Looks(state, LibraryLooks(library, key), side) { photo.image.toPixels() } }
    DisposableEffect(looks) { onDispose(looks::close) }
    return looks
}

/** What is edited: the photo without its edit. */
internal sealed interface Source {
    data object Loading : Source

    /** Neither the phone nor, just now, the server has it. */
    data object Missing : Source

    class Ready(
        /** By what the photo is looked at; what shows is the [negative]. */
        val image: Bitmap,
        val size: PhotoSize,
    ) : Source {
        /** As its file is, at first as [image] has it. */
        var negative by mutableStateOf(Negative(image))

        /** With the retouching of the edit, as soon as that is drawn. */
        var retouched: Negative by mutableStateOf(negative)

        /** That with its noise and sharpness, as soon as they are drawn; null while the edit has none. */
        var refined: Negative? by mutableStateOf(null)

        /** The light on the sensor behind it, as long as that is there and the screen shows the editor. */
        var light: SensorPicture? by mutableStateOf(null)
    }
}

internal suspend fun sourceOf(
    context: Context,
    library: Library,
    asset: Asset,
): Source {
    val image =
        try {
            uneditedOf(library, PhoneImages(context, library.phone), asset.key)
        } catch (_: ApiException) {
            null
        } ?: return Source.Missing
    return sourceOf(asset, image)
}

internal fun sourceOf(
    asset: Asset,
    image: Bitmap,
) = Source.Ready(image, photoSizeOf(asset.file.pixels, PhotoSize(image.width, image.height)))

internal val Resource.pixels: PhotoSize?
    get() = width?.let { width -> height?.let { PhotoSize(width, it) } }

/** The photo of [asset] as it is shown, for changes that start there. */
@Composable
internal fun rememberEditorState(
    asset: Asset,
    photo: Source.Ready,
    library: Library,
): EditorState {
    val editing by library.serverEditing.level.collectAsStateWithLifecycle()
    val state =
        rememberSaveable(asset.key, saver = EditorState.Saver) {
            val draft = PhotoDraft.of(asset.edit?.settings ?: PhotoEdit.NONE, photo.size)
            val colour = asset.edit?.colour?.let(Colour::of) ?: Colour.PLAIN
            EditorState(Step(draft, colour, asset.edit?.masks.orEmpty(), asset.edit?.retouch ?: Retouch.NONE))
        }
    SideEffect { state.editing = editing }
    return state
}

/** What can be changed, each with its own controls, on servers that draw it. */
internal enum class EditorTab(
    @StringRes val label: Int,
    @DrawableRes val icon: Int,
    /** From which level of [elea.store.Library.serverEditing] on. */
    val since: Int = 0,
) {
    LOOKS(R.string.looks, R.drawable.lucide_swatch_book),
    CROP(R.string.edit_crop, R.drawable.lucide_crop),
    LIGHT(R.string.edit_light, R.drawable.lucide_sun),
    COLOUR(R.string.edit_colour, R.drawable.lucide_palette),
    DETAIL(R.string.edit_detail, R.drawable.lucide_sparkles, since = 1),
    MASKS(R.string.edit_masks, R.drawable.lucide_circle_dashed, since = MASKS_SINCE),
    RETOUCH(R.string.edit_retouch, R.drawable.lucide_bandage, since = RETOUCH_SINCE),
}

/** What an editor works with, and what of it the server draws. */
@Stable
internal class Desk(
    val tabs: List<EditorTab>,
    val detail: List<Setting>,
    val tilts: Boolean,
    val tints: Boolean,
    val shapes: Boolean,
    /** Null where there is nothing to say of it. */
    val subjects: SubjectOffer?,
    /** Null while none of the persons in the photo is to be chosen. */
    val choice: PersonChoice?,
    val photo: Source.Ready,
    val state: EditorState,
    val masks: MaskTool,
    val spots: SpotTool,
    /** Null where the server does not darken any. */
    val eyes: EyeTool?,
    val magnifier: Magnifier,
    val white: PhotoPicker<Balance>,
    val ranges: RangeTool,
    /** Of the colour that the chosen mask is left in. */
    val tint: PhotoPicker<TintRange>,
    val darkroom: Darkroom,
    val looks: Looks,
    val improvements: Improvements,
    /** As [lackOf] has it. */
    @get:StringRes val lack: Int?,
    val history: EditHistory,
    val presets: NewPresets,
    /** Null where the server keeps none. */
    val versions: KeptVersions?,
    val labels: Labels,
) {
    /** What retouches the photo now, where that is red eyes. */
    val openEyes: EyeTool? get() = eyes?.takeIf { it.isOn }

    /** Whether something is being looked for that is to be part of the edit. */
    val isSearching: Boolean
        get() = spots.isSearching || eyes?.isSearching == true || subjects?.search?.isAwaited == true

    /** The settings and sections on a [tab], of which the user [chose] one; null when it has other controls. */
    fun offered(
        tab: EditorTab,
        chose: Enum<*>?,
    ): Offered? =
        when (tab) {
            EditorTab.CROP, EditorTab.LOOKS, EditorTab.MASKS, EditorTab.RETOUCH -> null
            EditorTab.LIGHT -> Offered(LIGHT, LIGHT_SECTIONS, chose)
            EditorTab.COLOUR -> Offered(COLOUR, COLOUR_SECTIONS, chose, white, ranges)
            EditorTab.DETAIL -> Offered(detail, emptyList(), chose)
        }
}

@Composable
private fun Editor(
    desk: Desk,
    zoom: StageZoom,
    saved: EditState?,
    isSaving: Boolean,
    onBack: (Float) -> Unit,
    onClose: () -> Unit,
    onSave: (VersionNames?) -> Unit,
) {
    val (state, darkroom) = desk.state to desk.darkroom
    var asks by rememberSaveable { mutableStateOf(false) }
    var opened by rememberSaveable { mutableStateOf(EditorTab.LOOKS) }
    val tab = if (opened in desk.tabs) opened else EditorTab.LOOKS
    val needsDetail =
        tab == EditorTab.DETAIL || (tab == EditorTab.MASKS && desk.masks.part.setting in Recipe.DETAILS)
    LaunchedEffect(needsDetail, darkroom) { if (needsDetail) darkroom.expectDetail() }
    // Saved again, an edit the server could not draw is tried once more.
    val isChanged = state.isChanged || desk.isSearching
    var waits by rememberSaveable { mutableStateOf(false) }
    // Those to save it as a version with: its own, and that of the one before.
    var names by rememberSaveable { mutableStateOf<Pair<String, String?>?>(null) }
    var asksName by rememberSaveable { mutableStateOf(false) }
    val saves = isSaving || waits
    val save by rememberUpdatedState(onSave)
    LaunchedEffect(waits, desk) {
        if (!waits) return@LaunchedEffect
        val waited = desk.isSearching
        snapshotFlow { desk.isSearching }.first { !it }
        waits = false
        // The user has to see that a spot, an eye, the subject or the sky is not there.
        val notices =
            listOf(desk.spots.notice?.takeIf { it.isMissing }, desk.eyes?.notice, desk.subjects?.search?.notice)
        val isMissing = waited && notices.any { it != null }
        if (!isMissing) save(names?.let { (own, earlier) -> VersionNames(own, earlier) })
    }
    val canSave = !saves && (isChanged || saved == EditState.FAILED)
    val leave = { if (isChanged) asks = true else onClose() }
    // What asks first does not go along with the finger.
    FollowBack({ if (!isChanged) onBack(it) }) { if (!saves) leave() }
    var isFull by rememberSaveable { mutableStateOf(false) }
    BackHandler(isFull) { isFull = false }
    var showsHistory by rememberSaveable { mutableStateOf(false) }
    val closeHistory = { showsHistory = false }
    BackHandler(showsHistory, closeHistory)
    val isCrop = tab == EditorTab.CROP && !showsHistory
    SideEffect {
        state.isRetouching = tab == EditorTab.RETOUCH && !showsHistory
        desk.spots.isFull = isFull
        desk.eyes?.isFull = isFull
    }
    if (isFull) FullScreen(state, isCrop, onLeave = { isFull = false })
    val messages = remember { SnackbarHostState() }
    PresetsSaved(desk.presets, messages)
    var chosen by rememberSaveable { mutableStateOf(emptyMap<EditorTab, Enum<*>>()) }
    val offered = desk.offered(tab, chosen[tab])
    SideEffect { desk.magnifier.setting = if (showsHistory) null else offered?.chosen as? Setting }
    val showsMasks = tab == EditorTab.MASKS && !showsHistory
    // Undoing elsewhere is for what shows there.
    LaunchedEffect(showsMasks, desk.subjects?.search) { if (!showsMasks) desk.subjects?.search?.dropPersons() }
    val choice = desk.choice?.takeIf { showsMasks }
    val (white, ranges, tint) = Triple(desk.white, desk.ranges, desk.tint)
    val picked = listOf(offered?.chosen, desk.masks.index, desk.masks.paints, choice != null)
    LaunchedEffect(white, ranges, tint, showsHistory, tab, picked) {
        white.turn(false)
        ranges.turn(false)
        tint.turn(false)
    }
    // It takes a while, which begins before the tap.
    LaunchedEffect(tint.isOn, darkroom) { if (tint.isOn) darkroom.canTint() }
    LaunchedEffect(white.isOn) { if (white.isOn) ranges.turn(false) }
    LaunchedEffect(ranges.isOn) { if (ranges.isOn) white.turn(false) }
    BackHandler(white.isOn) { white.turn(false) }
    BackHandler(ranges.isOn) { ranges.turn(false) }
    BackHandler(tint.isOn) { tint.turn(false) }
    BackHandler(choice != null) { choice?.onStop?.invoke() }
    val sign =
        when {
            choice != null -> stringResource(R.string.edit_persons_tap)
            ranges.isOn -> ranges.told()
            else -> white.told(R.string.edit_white_about) ?: tint.told(R.string.edit_mask_tint_about)
        }
    val dial = if (showsHistory || choice != null) null else dialOn(tab, offered, desk)
    var turns by remember { mutableStateOf(false) }
    // What the finger looks at is the photo.
    val controls = Modifier.fading((turns || ranges.isPulling) && isFull)
    val hint = rememberSwipeHint()
    var begun by remember { mutableStateOf(state.trail) }
    val onTurn = { isTurning: Boolean ->
        turns = isTurning
        if (isTurning) {
            begun = state.trail
        } else if (state.trail != begun) {
            hint.follow()
        }
    }
    val bar: @Composable () -> Unit = {
        Bar(
            desk,
            isCrop,
            canSave,
            saves,
            isFull,
            { isFull = it },
            { showsHistory = true },
            { asksName = true },
            leave,
        ) {
            names = null
            waits = true
        }
        val later = Lack.LATER.takeUnless { state.colour.isAllKnown }
        listOfNotNull(later, darkroom.lacking, darkroom.lackingOfArea).forEach { LackingNote(it) }
    }
    val stage: @Composable (Modifier) -> Unit = { modifier ->
        Box(modifier) {
            Stage(tab.takeUnless { showsHistory }, desk, zoom, dial, onTurn, messages)
            if (isFull) {
                TurnSign(dial, turns || ranges.isPulling)
                HintSign(isShown = hint.isNew && dial != null && !turns && sign == null)
            }
            PickSign(sign.takeUnless { turns || (isFull && ranges.isPulling) })
        }
    }
    val choose = { control: Enum<*> -> chosen = chosen + (tab to control) }
    val tools: @Composable (ToolSpace, Modifier) -> Unit = { space, modifier ->
        if (showsHistory) {
            HistoryPanel(desk.history, desk.versions, desk.labels, closeHistory, modifier)
        } else {
            Tools(desk, tab, offered, choose, { opened = EditorTab.MASKS }, messages, space, modifier)
        }
    }
    BoxWithConstraints(Modifier.fillMaxSize().telling(state).safeDrawingPadding()) {
        val (width, height) = maxWidth to maxHeight
        val beside = SidePanel.coerceAtMost(width / 2)
        val isRail =
            isFull ||
                (
                    tabRoomIn(beside - TabMargin * 2, desk.tabs.size) == TabRoom.NONE &&
                        height >= railHeightOf(desk.tabs.size)
                )
        if (height < Tall || width > height * 1.2f) {
            Row {
                if (isRail) Rail(desk.tabs, tab, { opened = it }, controls.align(Alignment.CenterVertically))
                stage(Modifier.weight(1f).fillMaxHeight())
                val isWide = showsHistory || offered?.chosen !is Setting
                val side =
                    if (isFull) {
                        sideOf(state, isWide, width, height, LocalDensity.current.fontScale)
                    } else {
                        beside
                    }
                val room by animateDpAsState(side, Motion.control(), label = "side")
                // The photo glides to its new size, and the controls are laid out for theirs but once.
                val whole = Modifier.wrapContentWidth(Alignment.Start, unbounded = true).width(side)
                Column(
                    controls
                        .width(room)
                        .fillMaxHeight()
                        .clipToBounds()
                        .then(whole),
                ) {
                    bar()
                    tools(if (isFull) ToolSpace.NARROW else ToolSpace.BESIDE, Modifier.weight(1f))
                    if (!showsHistory && !isRail) {
                        val space = PaddingValues(start = TabMargin, end = TabMargin, bottom = 4.dp)
                        Tabs(desk.tabs, tab, { opened = it }, space, Modifier.align(Alignment.CenterHorizontally))
                    }
                }
            }
        } else {
            Column {
                Column(controls) { bar() }
                stage(Modifier.weight(1f).fillMaxWidth())
                Column(controls.animateContentSize(Motion.control())) {
                    // Large text must leave some of the photo.
                    val room = if (showsHistory) Modifier.height(height / 2) else Modifier.heightIn(max = height / 2)
                    tools(if (isFull) ToolSpace.LOW else ToolSpace.BELOW, room)
                    if (!showsHistory) {
                        val space = PaddingValues(TabMargin, 4.dp, TabMargin, 12.dp)
                        Tabs(desk.tabs, tab, { opened = it }, space, Modifier.align(Alignment.CenterHorizontally))
                    }
                }
            }
        }
    }
    if (desk.presets.isOpen) {
        val groups =
            remember(desk.looks.offers) {
                desk.looks.offers
                    .shelves(desk.labels.sorting())
                    .mapNotNull { it.group }
            }
        PresetDialog(
            desk.presets,
            state.colour
                .carried(Base.PICTURE)
                .colour.adjustments,
            groups,
        )
    }
    if (asksName && desk.versions != null) {
        val versions = desk.versions
        SaveVersionDialog(versions.before, state.now.state, versions.all, desk.labels, { asksName = false }) {
            asksName = false
            names = it.name to it.earlier
            waits = true
        }
    }
    if (asks) {
        DiscardDialog(
            stringResource(R.string.edit_discard_text),
            onDiscard = {
                asks = false
                onClose()
            },
            onDismiss = { asks = false },
        )
    }
}

/** What a finger on the photo turns; null when the controls have no number that is chosen. */
@Composable
private fun dialOn(
    tab: EditorTab,
    offered: Offered?,
    desk: Desk,
): Dial? {
    val (state, labels) = desk.state to desk.labels
    val setting = offered?.chosen as? Setting
    val aimed = desk.ranges.aimed?.firstOrNull()
    return when {
        aimed != null -> {
            dialOf(state, RangePart(aimed, desk.ranges.part), labels)
                .run { Dial("${desk.ranges.told()}: $name", amount, change) }
        }

        setting != null -> {
            dialOf(state, setting, labels)
        }

        tab == EditorTab.LOOKS && desk.improvements.part != Part.PHOTO -> {
            desk.improvements.strength(labels)
        }

        tab == EditorTab.LOOKS && state.colour.style?.isMixable == true -> {
            strengthOf(state, labels)
        }

        tab == EditorTab.MASKS -> {
            dialOf(desk.masks, labels)
        }

        else -> {
            null
        }
    }
}

/** Where the controls of a tab are. */
internal enum class ToolSpace {
    /** Below the photo. */
    BELOW,

    /** Below it with as little height as possible. */
    LOW,

    BESIDE,

    /** Beside it with as little width as possible. */
    NARROW,
}

/** The controls of a [tab]. */
@Composable
private fun Tools(
    desk: Desk,
    tab: EditorTab,
    offered: Offered?,
    onChoose: (Enum<*>) -> Unit,
    onMasks: () -> Unit,
    messages: SnackbarHostState,
    space: ToolSpace,
    modifier: Modifier,
) {
    val (state, labels) = desk.state to desk.labels
    val isBeside = space == ToolSpace.BESIDE || space == ToolSpace.NARROW
    var showsTilts by rememberSaveable { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val resources = LocalResources.current
    // What was done to the photo is worth a word, but none that waits for the one before.
    val onTell = { text: Int ->
        messages.currentSnackbarData?.dismiss()
        scope.launch { messages.showSnackbar(resources.getString(text)) }
        Unit
    }
    BoxWithConstraints(modifier, if (isBeside) Alignment.Center else Alignment.TopStart) {
        val low = Modifier.padding(vertical = if (space == ToolSpace.LOW) 0.dp else 8.dp)
        val room = Modifier.verticalScroll(rememberScrollState()).then(low)
        when {
            offered != null -> {
                when (space) {
                    ToolSpace.BELOW -> ChosenAmount(state, offered, onChoose, labels, isInLine = false, low)
                    ToolSpace.LOW -> ChosenAmount(state, offered, onChoose, labels, isInLine = fitsInLine(), low)
                    ToolSpace.BESIDE -> Amounts(state, offered, onChoose, labels, room)
                    ToolSpace.NARROW -> AmountList(state, offered, onChoose, labels, Modifier.fillMaxSize())
                }
            }

            tab == EditorTab.LOOKS -> {
                val isHigh = space == ToolSpace.BESIDE && maxHeight >= HighPanel
                val place =
                    when {
                        isHigh -> LookSpace.BESIDE_HIGH
                        isBeside -> LookSpace.BESIDE
                        else -> LookSpace.BELOW
                    }
                val whole = if (isHigh) Modifier.fillMaxSize().then(low) else room
                val onKeep = { if (state.colour.isAllKnown) desk.presets.open() else onTell(R.string.preset_later) }
                val improving =
                    Improving(desk.improvements, desk.photo.image, desk.lack) {
                        desk.improvements.laid?.let { desk.masks.choose(it.masks.first()) }
                        onMasks()
                    }
                LookControls(state, desk.looks, labels, onKeep, onTell, place, whole, improving)
            }

            tab == EditorTab.MASKS -> {
                val tint = desk.tint.takeIf { desk.tints }
                val whole = if (isBeside) Modifier.fillMaxSize() else low
                val (subjects, image) = desk.subjects to desk.photo.image
                MaskControls(
                    state,
                    desk.masks,
                    tint,
                    desk.shapes,
                    subjects,
                    desk.choice,
                    image,
                    labels,
                    space,
                    whole,
                )
            }

            tab == EditorTab.RETOUCH -> {
                val whole = if (isBeside) Modifier.fillMaxSize().then(low) else low
                SpotControls(desk.spots, desk.eyes, labels, space, whole)
            }

            else -> {
                val onLevel = {
                    scope.launch { state.level(desk.tilts, desk.photo.image::levelOf).text?.let(onTell) }
                    Unit
                }
                CropControls(state, labels, desk.tilts, showsTilts, { showsTilts = it }, onLevel, room)
            }
        }
    }
}

/** The photo with what the controls of a [tab] show on it. */
@Composable
private fun Stage(
    tab: EditorTab?,
    desk: Desk,
    zoom: StageZoom,
    dial: Dial?,
    onTurn: (Boolean) -> Unit,
    messages: SnackbarHostState,
) = Box(Modifier.fillMaxSize().followedBy(desk.magnifier)) {
    val whole = Modifier.fillMaxSize()
    val isCrop = tab == EditorTab.CROP
    val grain = rememberGrain(desk.state, desk.darkroom, zoom, isCropping = isCrop)
    val cropped by animateFloatAsState(if (isCrop) 1f else 0f, Motion.control(), label = "crop")
    val (margin, share) = with(LocalDensity.current) { CropMargin.toPx() } * cropped to 1 - cropped
    // While it is cropped all of the photo shows, with some room around it, and it glides from one to the other.
    SideEffect {
        desk.state.margin = margin
        zoom.share = share
    }
    if (isCrop) {
        CropStage(desk.state, desk.darkroom, desk.photo.negative, zoom, desk.labels, whole)
    } else {
        // The red and the handles of a mask would cover the colours and the persons to choose from.
        val picks = desk.tint.isOn
        val choice = desk.choice
        val tool =
            when (tab) {
                EditorTab.MASKS -> choice ?: if (picks) desk.tint else desk.masks
                EditorTab.RETOUCH -> desk.openEyes ?: desk.spots
                EditorTab.DETAIL -> desk.magnifier
                EditorTab.COLOUR -> if (desk.ranges.isOn) desk.ranges else desk.white
                else -> null
            }
        PhotoStage(desk.state, desk.darkroom, grain, zoom, dial, whole, tool, onTurn)
        when (tab) {
            EditorTab.MASKS -> {
                if (choice != null) {
                    PersonStage(desk.state, choice, zoom, whole)
                } else if (!picks) {
                    MaskStage(desk.state, desk.masks, desk.darkroom, zoom, desk.labels, whole)
                }
            }

            EditorTab.RETOUCH -> {
                val eyes = desk.openEyes
                if (eyes == null) {
                    SpotStage(desk.state, desk.spots, desk.darkroom, zoom, desk.labels, whole)
                } else {
                    EyeStage(desk.state, eyes, desk.darkroom, zoom, desk.labels, whole)
                }
            }

            EditorTab.DETAIL -> {
                MagnifierLayer(desk.state, desk.magnifier, desk.darkroom, whole)
            }

            else -> {}
        }
    }
    SnackbarHost(messages, Modifier.align(Alignment.BottomCenter))
}

/** Tells in [messages] which presets were saved. */
@Composable
private fun PresetsSaved(
    presets: NewPresets,
    messages: SnackbarHostState,
) {
    val resources = LocalResources.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(presets, messages, resources, lifecycle) {
        presets.saved.showEach(lifecycle) { messages.showSnackbar(resources.getString(R.string.preset_saved, it)) }
    }
}

/** A place of its own for the bar with some [space] around it, so that it covers nothing. */
@Composable
private fun Tabs(
    tabs: List<EditorTab>,
    selected: EditorTab,
    onSelect: (EditorTab) -> Unit,
    space: PaddingValues,
    modifier: Modifier,
) = BoxWithConstraints(modifier) {
    // The page below the editor must not show through the glass.
    Spacer(Modifier.matchParentSize().glassSource(depth = 2f).background(MaterialTheme.colorScheme.background))
    val items = tabs.map { TabItem(stringResource(it.label), it.icon) }
    val open = tabs.indexOf(selected)
    val choose = { index: Int -> onSelect(tabs[index]) }
    val place = Modifier.padding(space)
    when (val room = tabRoomIn(maxWidth - TabMargin * 2, tabs.size)) {
        TabRoom.AMPLE, TabRoom.TIGHT -> TabBar(items, open, choose, place, isTight = room == TabRoom.TIGHT)
        TabRoom.NONE -> ScrollingTabs(items, open, choose, place)
    }
}

@Composable
private fun Bar(
    desk: Desk,
    isCrop: Boolean,
    canSave: Boolean,
    isSaving: Boolean,
    isFull: Boolean,
    onFull: (Boolean) -> Unit,
    onHistory: () -> Unit,
    onSaveVersion: () -> Unit,
    onLeave: () -> Unit,
    onSave: () -> Unit,
) {
    val state = desk.state
    BarLayout(Modifier.fillMaxWidth().padding(horizontal = 4.dp)) {
        IconAction(R.drawable.lucide_x, stringResource(R.string.edit_close), enabled = !isSaving, onClick = onLeave)
        Row {
            IconAction(
                R.drawable.lucide_undo_2,
                stringResource(R.string.undo),
                enabled = state.canUndo || desk.isSearching || desk.subjects?.search?.isOpen == true,
            ) {
                // What was set last is no step before it shows something.
                val isDropped = desk.subjects?.search?.drop() == true || desk.eyes?.dropLast() == true
                if (!isDropped && !desk.spots.dropLast()) state.undo()
            }
            IconAction(
                R.drawable.lucide_redo_2,
                stringResource(R.string.edit_redo),
                enabled = state.canRedo,
                onClick = state::redo,
            )
            // The controls beside the photo have no room for another one, and holding the photo does the same.
            if (!isFull) CompareButton(state, isCrop)
            val (icon, name) =
                if (isFull) {
                    R.drawable.lucide_minimize to R.string.edit_full_leave
                } else {
                    R.drawable.lucide_maximize to R.string.edit_full
                }
            IconAction(icon, stringResource(name)) { onFull(!isFull) }
            MoreMenu(state, desk.versions, isSaving, onHistory, onSaveVersion)
        }
        SaveButton(canSave, isSaving, onSave)
    }
}

/** What is seldom wanted. */
@Composable
private fun MoreMenu(
    state: EditorState,
    versions: KeptVersions?,
    isSaving: Boolean,
    onHistory: () -> Unit,
    onSaveVersion: () -> Unit,
) {
    var isOpen by remember { mutableStateOf(false) }
    Box {
        IconAction(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.more_actions)) { isOpen = true }
        DropdownMenu(isOpen, onDismissRequest = { isOpen = false }) {
            if (versions != null) {
                val own = versions.all.firstOrNull { it.isShown }?.takeUnless { state.isChanged }
                val obstacle =
                    when {
                        state.isOriginal -> stringResource(R.string.version_save_original)
                        own != null -> stringResource(R.string.version_kept_already, own.name)
                        else -> null
                    }
                DropdownMenuItem(
                    text = { ItemText(stringResource(R.string.version_save), obstacle) },
                    onClick = {
                        isOpen = false
                        onSaveVersion()
                    },
                    enabled = obstacle == null && !isSaving,
                    leadingIcon = { EleaIcon(R.drawable.lucide_bookmark_plus, null, size = 20.dp) },
                )
            }
            DropdownMenuItem(
                text = { Text(stringResource(R.string.history_title)) },
                onClick = {
                    isOpen = false
                    onHistory()
                },
                leadingIcon = { EleaIcon(R.drawable.lucide_rotate_ccw_clock, null, size = 20.dp) },
            )
            DropdownMenuItem(
                text = { Text(stringResource(R.string.action_reset_edit)) },
                onClick = {
                    isOpen = false
                    state.reset()
                },
                enabled = !state.isOriginal,
                leadingIcon = { EleaIcon(R.drawable.lucide_rotate_ccw, null, size = 20.dp) },
            )
        }
    }
}

/** Says what does not show here. */
@Composable
internal fun LackingNote(lack: Lack) =
    Text(
        stringResource(lack.text),
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = TextAlign.Center,
        style = MaterialTheme.typography.bodySmall,
    )

/**
 * Shows the original, or with light and colour or with retouching the photo without that, for as long as it is held; a
 * screen reader, which holds nothing, switches it.
 */
@Composable
private fun CompareButton(
    state: EditorState,
    isCrop: Boolean,
) {
    val (name, without) =
        when {
            isCrop -> R.string.edit_compare to R.string.edit_shows_original
            state.isRetouching -> R.string.edit_compare_retouch to R.string.edit_shows_unretouched
            else -> R.string.edit_compare_colour to R.string.edit_shows_plain
        }
    val label = stringResource(name)
    val shows = stringResource(if (state.compares) without else R.string.edit_shows_edit)
    val touches = remember { MutableInteractionSource() }
    val isHeld by touches.collectIsPressedAsState()
    LaunchedEffect(isHeld) { state.compares = isHeld }
    IconButton(
        onClick = {},
        Modifier.semantics {
            contentDescription = label
            stateDescription = shows
            onClick {
                state.compares = !state.compares
                true
            }
        },
        enabled =
            when {
                isCrop -> !state.isOriginal
                state.isRetouching -> !state.now.retouch.isEmpty
                else -> !state.isPlain
            },
        interactionSource = touches,
    ) { EleaIcon(R.drawable.lucide_columns_2, null) }
}

/** Instead of a photo that is on its way or [isMissing]. */
@Composable
internal fun Absent(
    isMissing: Boolean,
    onRetry: () -> Unit,
    onClose: () -> Unit,
    @StringRes close: Int = R.string.edit_close,
) {
    Box(Modifier.fillMaxSize().safeDrawingPadding()) {
        Box(Modifier.padding(4.dp)) {
            IconAction(R.drawable.lucide_x, stringResource(close), onClick = onClose)
        }
        if (isMissing) {
            Column(
                Modifier.align(Alignment.Center).padding(32.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterHorizontally,
            ) {
                Text(stringResource(R.string.edit_missing), textAlign = TextAlign.Center)
                Button(onRetry) { Text(stringResource(R.string.try_again)) }
            }
        } else {
            CircularProgressIndicator(Modifier.align(Alignment.Center))
        }
    }
}

/** An edit of a newer app, of which this one would lose what it does not know. */
@Composable
private fun UnknownEdit(
    onReset: () -> Unit,
    onClose: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.edit_unknown_title)) },
        text = { Text(stringResource(R.string.edit_unknown_text)) },
        confirmButton = { TextButton(onClose) { Text(stringResource(R.string.viewer_close)) } },
        dismissButton = {
            TextButton(
                {
                    onReset()
                    onClose()
                },
            ) { Text(stringResource(R.string.action_reset_edit)) }
        },
    )
}
