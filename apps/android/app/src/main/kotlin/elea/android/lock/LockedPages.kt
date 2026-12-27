package elea.android.lock

import android.app.Activity
import android.app.Application
import android.os.Build
import android.os.Bundle
import android.view.WindowManager

/** Tells the [lock] when pages of the app come and go, and keeps them out of the recent apps while that is on. */
internal class LockedPages(
    private val lock: AppLock,
) : Application.ActivityLifecycleCallbacks {
    private val pages = mutableSetOf<Activity>()
    private val shown = mutableSetOf<Activity>()

    /** The page on the screen, the one above if there are two. */
    val top: Activity? get() = shown.lastOrNull()

    /** Whether what is shown must be on no picture of the screen, whatever the user chose. */
    var isSecret = false
        set(value) {
            field = value
            hidePages()
        }

    /** Follows what the user chooses for as long as it runs. */
    suspend fun follow(): Nothing = lock.choice.collect { hidePages() }

    private fun hidePages() = pages.forEach { it.hide(lock.choice.value.isOn, isSecret) }

    override fun onActivityCreated(
        activity: Activity,
        savedInstanceState: Bundle?,
    ) {
        pages += activity
        activity.hide(lock.choice.value.isOn, isSecret)
    }

    override fun onActivityStarted(activity: Activity) {
        if (shown.isEmpty()) lock.shown()
        shown += activity
    }

    override fun onActivityStopped(activity: Activity) {
        shown -= activity
        if (shown.isEmpty()) lock.hidden(activity.isChangingConfigurations)
    }

    override fun onActivityDestroyed(activity: Activity) {
        pages -= activity
    }

    override fun onActivityResumed(activity: Activity) = Unit

    override fun onActivityPaused(activity: Activity) = Unit

    override fun onActivitySaveInstanceState(
        activity: Activity,
        outState: Bundle,
    ) = Unit
}

/** Before Android 13 there is only one way to do so, which takes screenshots away as well. */
internal val lockForbidsScreenshots = Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU

private fun Activity.hide(
    isHidden: Boolean,
    isSecret: Boolean,
) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) setRecentsScreenshotEnabled(!isHidden)
    if (isSecret || (isHidden && lockForbidsScreenshots)) {
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
    } else {
        window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }
}
