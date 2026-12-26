package elea.android.lock

import android.app.Activity
import android.app.KeyguardManager
import android.content.Intent
import android.os.Bundle
import kotlinx.coroutines.CompletableDeferred

/**
 * Asks on Android 10, invisible itself. The `BiometricPrompt` there tells the app that it was cancelled as soon as the
 * user goes on to the PIN and never that this was right, so whoever has a wet finger would stay locked out.
 */
internal class AskActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState != null) return
        @Suppress("DEPRECATION") // What replaces it does not work on Android 10.
        val question =
            getSystemService(KeyguardManager::class.java)
                .createConfirmDeviceCredentialIntent(intent.getStringExtra(TITLE), null)
        // Without a question the screen lock has just been taken away.
        if (question == null) finish() else startActivityForResult(question, 0)
    }

    override fun onActivityResult(
        requestCode: Int,
        resultCode: Int,
        data: Intent?,
    ) {
        waiting?.complete(if (resultCode == RESULT_OK) Answer.Yes else Answer.No())
        finish()
    }

    override fun onDestroy() {
        super.onDestroy()
        if (isFinishing) waiting?.complete(Answer.Interrupted)
    }

    companion object {
        private const val TITLE = "title"

        /** Who asked, for as long as the process lives. */
        private var waiting: CompletableDeferred<Answer>? = null

        /** Asks over [page], so that both come and go together. */
        suspend fun ask(
            page: Activity,
            title: String,
        ): Answer {
            val answer = CompletableDeferred<Answer>()
            waiting = answer
            page.startActivity(Intent(page, AskActivity::class.java).putExtra(TITLE, title))
            return answer.await()
        }
    }
}
