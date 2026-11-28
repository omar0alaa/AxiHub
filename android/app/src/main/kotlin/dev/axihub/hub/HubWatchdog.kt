package dev.axihub.hub

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.os.Build
import dev.axihub.AxiHubApp

/**
 * A second way back for the hub: a periodic job (every 15 minutes, kept across restarts) that
 * starts the hub when it should run and does not. It covers what the boot and update broadcasts
 * cannot: the system stopping the service, or a broadcast it held back.
 *
 * Starting a foreground service from a job is allowed when the user has exempted AxiHub from
 * battery optimisation (setup asks for it); without the exemption Android 12 and later refuse,
 * and that is logged. ColorOS and HarmonyOS may also refuse to run the job at all while auto
 * launch is off. Each run is recorded as evidence for setup (StartEvidence.watchdogAt).
 */
class HubWatchdog : JobService() {
    override fun onStartJob(params: JobParameters?): Boolean {
        val app = application as AxiHubApp
        val prefs = app.prefs
        prefs.startEvidence = prefs.startEvidence.copy(watchdogAt = System.currentTimeMillis())
        val phase = app.controller.state.value.phase
        if (prefs.hubEnabled && (phase == HubPhase.Off || phase is HubPhase.Failed)) {
            runCatching { HubService.start(this) }
                .onSuccess { app.controller.log("the watchdog started the hub (it was not running)") }
                .onFailure { app.controller.log("the watchdog could not start the hub: ${it.javaClass.simpleName}: ${it.message}") }
        }
        return false
    }

    override fun onStopJob(params: JobParameters?): Boolean = false

    companion object {
        private const val JOB_ID = 4711

        /** Schedules the job once; it then keeps itself (persisted across restarts). */
        fun ensureScheduled(context: Context) {
            val js = context.getSystemService(JobScheduler::class.java) ?: return
            if (js.getPendingJob(JOB_ID) != null) return
            val job = JobInfo.Builder(JOB_ID, ComponentName(context, HubWatchdog::class.java))
                .setPeriodic(15 * 60_000L, 5 * 60_000L)
                .setPersisted(true)
                .apply { if (Build.VERSION.SDK_INT >= 28) setImportantWhileForeground(false) }
                .build()
            runCatching { js.schedule(job) }
        }
    }
}
