package elea.backup

import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Context
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.PersistableBundle
import android.provider.MediaStore
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.seconds

/** Asks Android's job scheduler. Job ids belong to the whole app, so these keep to a range of their own. */
internal class AndroidJobs(
    private val context: Context,
) : Jobs {
    private val scheduler = context.getSystemService(JobScheduler::class.java)

    override fun knows(wake: Wake): Boolean =
        scheduler.getPendingJob(wake.occasion.jobId)?.extras?.getString(CONDITIONS) == wake.conditions.toString()

    override fun schedule(wake: Wake) {
        scheduler.schedule(job(wake))
    }

    override fun cancel(occasion: Occasion) = scheduler.cancel(occasion.jobId)

    override fun cancelTransfer() = scheduler.cancel(TRANSFER_JOB)

    private fun job(wake: Wake): JobInfo {
        val builder = builder(wake.occasion.jobId, wake.conditions)
        when (wake.occasion) {
            Occasion.MEDIA -> {
                for (uri in listOf(
                    MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                    MediaStore.Video.Media.EXTERNAL_CONTENT_URI,
                )) {
                    builder.addTriggerContentUri(
                        JobInfo.TriggerContentUri(uri, JobInfo.TriggerContentUri.FLAG_NOTIFY_FOR_DESCENDANTS),
                    )
                }
                // Long enough to take the shots of a burst together, and no longer.
                builder.setTriggerContentUpdateDelay(1.seconds.inWholeMilliseconds)
                builder.setTriggerContentMaxDelay(10.seconds.inWholeMilliseconds)
            }

            Occasion.LEFT -> {
                builder.setPersisted(true).setMinimumLatency(wake.delay.inWholeMilliseconds)
            }

            Occasion.ROUTINE -> {
                builder.setPersisted(true).setPeriodic(6.hours.inWholeMilliseconds)
            }
        }
        return builder.build()
    }

    override fun transfer(conditions: Conditions) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return
        if (scheduler.getPendingJob(TRANSFER_JOB)?.extras?.getString(CONDITIONS) == conditions.toString()) return
        scheduler.schedule(builder(TRANSFER_JOB, conditions).setUserInitiated(true).setPersisted(true).build())
    }

    private fun builder(
        id: Int,
        conditions: Conditions,
    ) = JobInfo
        .Builder(id, ComponentName(context, BackupJobService::class.java))
        .setRequiredNetwork(network(conditions.overMobile))
        .setRequiresCharging(conditions.charging)
        .setExtras(PersistableBundle().apply { putString(CONDITIONS, conditions.toString()) })

    /** What [Network] calls unmetered, or everything but roaming. A job without a network finds it blocked. */
    private fun network(overMobile: Boolean): NetworkRequest {
        val request =
            NetworkRequest
                .Builder()
                .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_ROAMING)
                // The server may only be reachable through one.
                .removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
        if (!overMobile) {
            request
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET)
        }
        return request.build()
    }

    companion object {
        private const val FIRST_JOB = 4_711_000
        const val TRANSFER_JOB = FIRST_JOB + 9
        private const val CONDITIONS = "conditions"

        private val Occasion.jobId: Int get() = FIRST_JOB + ordinal

        fun occasion(jobId: Int): Occasion? = Occasion.entries.find { it.jobId == jobId }
    }
}
