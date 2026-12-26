package elea.android.ui.photos.text

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.os.Build
import android.view.ActionMode
import android.view.Menu
import android.view.MenuItem
import android.view.View
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.Clipboard
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.UriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.AnnotatedString
import androidx.core.net.toUri
import elea.android.R
import elea.android.ui.photos.accessibilityServiceRuns
import elea.android.ui.photos.placedAt
import elea.engine.CodeText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** What can be done with text from a photo. */
internal class TextActions(
    private val context: Context,
    private val clipboard: Clipboard,
    private val browser: UriHandler,
    private val scope: CoroutineScope,
    private val messages: SnackbarHostState,
) {
    fun copy(text: String) {
        scope.launch {
            clipboard.setClipEntry(ClipEntry(ClipData.newPlainText(null, text)))
            // Newer ones say so themselves.
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) say(R.string.viewer_text_copied)
        }
    }

    fun share(text: String) {
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        context.startActivity(Intent.createChooser(send, null))
    }

    /** Opens a page, or an e-mail or a call to begin. */
    fun open(link: TextLink) {
        try {
            browser.openUri(link.address)
        } catch (_: IllegalArgumentException) {
            scope.launch { say(R.string.viewer_text_no_app) }
        }
    }

    /** Opens the page a QR code leads to, as a browser opens a link. An [address] is never anything but a page. */
    fun open(address: CodeText.Address) {
        val view = Intent(Intent.ACTION_VIEW, address.href.toUri()).addCategory(Intent.CATEGORY_BROWSABLE)
        try {
            context.startActivity(view)
        } catch (_: ActivityNotFoundException) {
            scope.launch { say(R.string.viewer_text_no_app) }
        }
    }

    private suspend fun say(text: Int) = messages.showSnackbar(context.getString(text))
}

@Composable
internal fun rememberTextActions(messages: SnackbarHostState): TextActions {
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val browser = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    return remember(context, clipboard, browser, scope, messages) {
        TextActions(context, clipboard, browser, scope, messages)
    }
}

/** The system's bar for selected text, at the [bounds] of the [selection] unless a finger is changing that. */
@Composable
internal fun TextToolbar(
    selection: TextSelection,
    bounds: () -> Rect?,
    actions: TextActions,
) {
    val view = LocalView.current
    val resources = LocalResources.current
    val area = rememberUpdatedState(bounds)
    val shows = selection.selected != null && !selection.isHeld
    LaunchedEffect(view, selection, actions, shows) {
        if (!shows) return@LaunchedEffect
        val bar =
            TextBar(
                selection,
                bounds = { area.value() },
                share = resources.getString(R.string.action_send),
                actions,
            )
        val mode = view.startActionMode(bar, ActionMode.TYPE_FLOATING) ?: return@LaunchedEffect
        try {
            coroutineScope {
                launch { snapshotFlow { area.value() }.collect { mode.invalidateContentRect() } }
                launch { snapshotFlow { selection.hasAll }.collect { mode.invalidate() } }
                awaitCancellation()
            }
        } finally {
            mode.finish()
        }
    }
}

private class TextBar(
    private val selection: TextSelection,
    private val bounds: () -> Rect?,
    private val share: String,
    private val actions: TextActions,
) : ActionMode.Callback2() {
    override fun onCreateActionMode(
        mode: ActionMode,
        menu: Menu,
    ): Boolean {
        menu.add(Menu.NONE, android.R.id.copy, 0, android.R.string.copy)
        menu.add(Menu.NONE, android.R.id.shareText, 1, share)
        menu.add(Menu.NONE, android.R.id.selectAll, 2, android.R.string.selectAll)
        return true
    }

    override fun onPrepareActionMode(
        mode: ActionMode,
        menu: Menu,
    ): Boolean {
        menu.findItem(android.R.id.selectAll).isVisible = !selection.hasAll
        return true
    }

    override fun onActionItemClicked(
        mode: ActionMode,
        item: MenuItem,
    ): Boolean {
        when (item.itemId) {
            android.R.id.copy -> {
                actions.copy(selection.text)
                selection.clear()
            }

            android.R.id.shareText -> {
                actions.share(selection.text)
            }

            else -> {
                selection.selectAll()
            }
        }
        return true
    }

    override fun onDestroyActionMode(mode: ActionMode) = Unit

    override fun onGetContentRect(
        mode: ActionMode,
        view: View,
        outRect: android.graphics.Rect,
    ) {
        val area = bounds() ?: return
        outRect.set(area.left.roundToInt(), area.top.roundToInt(), area.right.roundToInt(), area.bottom.roundToInt())
    }
}

/**
 * The text as nodes for accessibility services, row by row, and after it the [codes]; there are none while no such
 * service runs.
 */
@Composable
internal fun TextRows(
    lines: List<PlacedLine>,
    codes: List<PlacedCode>,
    boundsOf: (PlacedLine) -> Rect,
    actions: TextActions,
    onCode: (String) -> Unit,
) {
    if (!accessibilityServiceRuns()) return
    val rows = remember(lines) { lines.rows() }
    val copy = stringResource(android.R.string.copy)
    val share = stringResource(R.string.action_send)
    val resources = LocalResources.current
    Box(Modifier.fillMaxSize().semantics { isTraversalGroup = true }) {
        rows.forEachIndexed { index, row ->
            val all = lines.slice(row)
            val said = all.joinToString(" ") { it.textOf(it.words.indices) }
            Spacer(
                Modifier
                    .placedAt {
                        around(all.map(boundsOf))
                    }.semantics {
                        text = AnnotatedString(said)
                        traversalIndex = index.toFloat()
                        customActions =
                            all.flatMap { line ->
                                line.links.map { link ->
                                    val label =
                                        resources.getString(R.string.viewer_text_open, line.textOf(link.words))
                                    CustomAccessibilityAction(label) {
                                        actions.open(link)
                                        true
                                    }
                                }
                            } +
                            listOf(copy to actions::copy, share to actions::share).map { (label, act) ->
                                CustomAccessibilityAction(label) {
                                    act(said)
                                    true
                                }
                            }
                    },
            )
        }
        codes.forEachIndexed { index, code ->
            val said = remember(code) { CodeText.of(code.text).address?.host ?: code.text.take(SPOKEN) }
            val label = stringResource(R.string.viewer_code_of, said)
            Spacer(
                Modifier.placedAt { boundsOf(code.area) }.semantics {
                    contentDescription = label
                    role = Role.Button
                    traversalIndex = (rows.size + index).toFloat()
                    onClick {
                        onCode(code.text)
                        true
                    }
                },
            )
        }
    }
}

/** The most letters of a code that are read out. */
private const val SPOKEN = 80
