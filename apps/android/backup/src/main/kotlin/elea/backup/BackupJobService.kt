package elea.backup

import android.app.job.JobParameters
import android.app.job.JobService
import android.database.SQLException
import android.os.Build
import android.util.Log
import androidx.annotation.RequiresApi
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.sample
import kotlinx.coroutines.launch
import kotlin.time.Duration.Companion.seconds

/** Lends the backup the time Android grants its jobs. Its state is touched on the main thread only. */
internal class BackupJobService : JobService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val running = mutableMapOf<Int, Job>()

    override fun onStartJob(params: JobParameters): Boolean {
        val backup = (applicationContext as? BackupHost)?.backup ?: return false
        val occasion = AndroidJobs.occasion(params.jobId)
        // Started lazily, so that the map holds it before it can end.
        val job =
            scope.launch(start = CoroutineStart.LAZY) {
                try {
                    val waiting = backup.run(occasion)
                    running.remove(params.jobId)
                    backup.finished(occasion, waiting)
                    jobFinished(params, false)
                } catch (e: SQLException) {
                    running.remove(params.jobId)
                    Log.w(LOG_TAG, "cannot write the record", e)
                    // A job that waits for new media would never start again; the others come back later and later.
                    jobFinished(params, occasion != Occasion.MEDIA)
                }
            }
        running[params.jobId] = job
        if (params.jobId == AndroidJobs.TRANSFER_JOB && Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            showProgress(params, backup, job)
        }
        job.start()
        return true
    }

    @OptIn(FlowPreview::class)
    @RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    private fun showProgress(
        params: JobParameters,
        backup: Backup,
        job: Job,
    ) {
        val notifications = Notifications(this)

        fun show(progress: Progress) =
            setNotification(
                params,
                Notifications.TRANSFER,
                notifications.transfer(progress),
                JOB_END_NOTIFICATION_POLICY_REMOVE,
            )
        // Android wants one at once.
        show(Progress(0, 0))
        val shown = scope.launch { backup.progress.sample(1.seconds).collect(::show) }
        job.invokeOnCompletion { shown.cancel() }
    }

    override fun onStopJob(params: JobParameters): Boolean {
        // Without an entry the run is over and has asked for its next turn itself.
        val job = running.remove(params.jobId) ?: return false
        job.cancel()
        val backup = (applicationContext as? BackupHost)?.backup ?: return false
        return when (val occasion = AndroidJobs.occasion(params.jobId)) {
            Occasion.LEFT -> {
                true
            }

            null -> {
                Build.VERSION.SDK_INT < Build.VERSION_CODES.S || params.stopReason != JobParameters.STOP_REASON_USER
            }

            else -> {
                backup.interruptedBy(occasion)
                false
            }
        }
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }
}
