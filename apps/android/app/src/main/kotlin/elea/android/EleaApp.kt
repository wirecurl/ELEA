package elea.android

import android.app.Application
import android.os.SystemClock
import elea.android.hidden.KeystoreFinger
import elea.android.lock.AndroidLock
import elea.android.lock.AppLock
import elea.android.lock.LockPreferences
import elea.android.lock.LockedPages
import elea.android.memories.MemoryNotification
import elea.android.memories.MemoryReceiver
import elea.android.memories.ReminderPreferences
import elea.android.memories.Reminders
import elea.android.session.KeystoreBox
import elea.android.session.ReturnActivity
import elea.android.ui.photos.edit.BitmapPainter
import elea.android.widget.Widgets
import elea.backup.Backup
import elea.backup.BackupHost
import elea.core.ApiClient
import elea.core.BrowserPages
import elea.core.BrowserSignIn
import elea.core.Problem
import elea.core.Session
import elea.core.SessionFiles
import elea.core.SessionState
import elea.core.checkServer
import elea.store.Libraries
import elea.store.Library
import elea.store.Memory
import elea.store.Scope
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.Dispatcher
import okhttp3.HttpUrl
import okhttp3.OkHttpClient
import java.time.Duration
import java.time.LocalDate
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** Holds what there is one of in the app. */
class EleaApp :
    Application(),
    BackupHost {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val http by lazy {
        OkHttpClient
            .Builder()
            // The event stream holds one request for good; the default of five would leave little for photos.
            .dispatcher(Dispatcher().apply { maxRequestsPerHost = 16 })
            .connectTimeout(Duration.ofSeconds(10))
            .readTimeout(Duration.ofSeconds(60))
            .build()
    }
    private val sessionFiles by lazy { SessionFiles(noBackupFilesDir.resolve("session"), KeystoreBox("session")) }

    val appearance by lazy { Appearance(this) }
    internal val lock: AppLock by lazy {
        AppLock(LockPreferences(this), AndroidLock(this) { pages.top }, scope) {
            SystemClock.elapsedRealtime().milliseconds
        }
    }
    internal val pages by lazy { LockedPages(lock) }
    internal val finger by lazy { KeystoreFinger(this, noBackupFilesDir.resolve("hidden")) }
    val libraries by lazy { Libraries(noBackupFilesDir, cacheDir, BitmapPainter(this)) }
    val session by lazy { Session(http, sessionFiles, scope) }
    override val backup by lazy { Backup.create(this, session.state) }
    private val memoryNotice by lazy { MemoryNotification(this) { lock.choice.value.isOn } }
    internal val reminders by lazy {
        Reminders(
            ReminderPreferences(this),
            alarm = { MemoryReceiver.setAlarm(this, it) },
            memoryNotice,
            ::memories,
        )
    }
    internal val widgets by lazy { Widgets(this) }
    val browserSignIn by lazy {
        BrowserSignIn(http, session, sessionFiles, scope, ::browserPages) {
            // Allowed from the background because the browser's tab lies above the app's own activity.
            startActivity(MainActivity.front(this))
        }
    }

    override fun onCreate() {
        super.onCreate()
        registerActivityLifecycleCallbacks(pages)
        scope.launch { pages.follow() }
        scope.launch { lock.follow(session.state) }
        scope.launch {
            // One from before it was turned on shows a photo.
            lock.choice
                .map { it.isOn }
                .distinctUntilChanged()
                .drop(1)
                .collect { if (it) memoryNotice.withdraw() }
        }
        scope.launch {
            session.restore()
            browserSignIn.resume()
        }
        scope.launch { libraries.follow(session.state) }
        scope.launch { reminders.follow(session.state) }
        scope.launch { memoryNotice.follow() }
        // The key it keeps is the user's, and the server forgets it with the sign-in.
        scope.launch { session.state.collect { if (it == SessionState.SignedOut) finger.forget() } }
        scope.launch { widgets.follow() }
        // It follows the session from the start: what it stores goes when the person signs out.
        scope.launch(Dispatchers.IO) { backup }
    }

    suspend fun checkServer(server: HttpUrl): Problem? = ApiClient(http, server, token = null).checkServer()

    /** The library of who is signed in, once it is open; null when nobody is or it cannot be opened. */
    internal suspend fun library(): Library? {
        if (session.state.first { it != SessionState.Starting } !is SessionState.SignedIn) return null
        return withTimeoutOrNull(LONGEST_OPENING) { libraries.current.filterNotNull().first() }
    }

    /** The memories of a [day], for telling of them while the app is closed; null when nobody is signed in any more. */
    private suspend fun memories(day: LocalDate): List<Memory>? {
        val library = library() ?: return null
        catchUp(library)
        return if (library.status.value.signedOut) null else library.memories(day, Scope.ALL).first()
    }

    /** Asks the server for changes, briefly: a [library] follows it only while the app is open. */
    internal suspend fun catchUp(library: Library) {
        withTimeoutOrNull(LONGEST_SYNC) { library.refresh() }
    }

    private fun browserPages(): BrowserPages {
        val name = getString(R.string.app_name)
        return BrowserPages(
            done = getString(R.string.browser_page_done, name),
            refused = getString(R.string.browser_page_refused, name),
            back = BrowserPages.Link(getString(R.string.browser_page_back, name), ReturnActivity.link(this)),
        )
    }

    private companion object {
        val LONGEST_OPENING = 10.seconds
        val LONGEST_SYNC = 5.seconds
    }
}
