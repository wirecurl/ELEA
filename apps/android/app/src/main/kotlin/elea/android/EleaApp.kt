package elea.android

import android.app.Application
import elea.android.session.KeystoreBox
import elea.android.session.ReturnActivity
import elea.android.ui.photos.edit.BitmapPainter
import elea.backup.Backup
import elea.backup.BackupHost
import elea.core.ApiClient
import elea.core.BrowserPages
import elea.core.BrowserSignIn
import elea.core.Problem
import elea.core.Session
import elea.core.SessionFiles
import elea.core.checkServer
import elea.store.Libraries
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import okhttp3.Dispatcher
import okhttp3.HttpUrl
import okhttp3.OkHttpClient
import java.time.Duration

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
    val libraries by lazy { Libraries(noBackupFilesDir, cacheDir, BitmapPainter(this)) }
    val session by lazy { Session(http, sessionFiles, scope) }
    override val backup by lazy { Backup.create(this, session.state) }
    val browserSignIn by lazy {
        BrowserSignIn(http, session, sessionFiles, scope, ::browserPages) {
            // Allowed from the background because the browser's tab lies above the app's own activity.
            startActivity(MainActivity.front(this))
        }
    }

    override fun onCreate() {
        super.onCreate()
        scope.launch {
            session.restore()
            browserSignIn.resume()
        }
        scope.launch { libraries.follow(session.state) }
        // It follows the session from the start: what it stores goes when the person signs out.
        scope.launch(Dispatchers.IO) { backup }
    }

    suspend fun checkServer(server: HttpUrl): Problem? = ApiClient(http, server, token = null).checkServer()

    private fun browserPages(): BrowserPages {
        val name = getString(R.string.app_name)
        return BrowserPages(
            done = getString(R.string.browser_page_done, name),
            refused = getString(R.string.browser_page_refused, name),
            back = BrowserPages.Link(getString(R.string.browser_page_back, name), ReturnActivity.link(this)),
        )
    }
}
