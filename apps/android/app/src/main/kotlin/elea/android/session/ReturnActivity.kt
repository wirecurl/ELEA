package elea.android.session

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import elea.android.MainActivity

/**
 * Where the link on the page after a sign-in through the browser leads: it only brings the app back to the front. The
 * link carries nothing, since any page and any app can open it.
 */
class ReturnActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        startActivity(MainActivity.front(this))
        finish()
    }

    companion object {
        /** The link as Android's browsers understand it, for this app and no other. */
        fun link(context: Context): String =
            Intent(Intent.ACTION_VIEW, Uri.fromParts(context.packageName, "return", null))
                .addCategory(Intent.CATEGORY_BROWSABLE)
                .setPackage(context.packageName)
                .toUri(Intent.URI_INTENT_SCHEME)
    }
}
