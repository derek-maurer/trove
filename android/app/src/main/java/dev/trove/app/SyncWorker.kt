package dev.trove.app

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.util.concurrent.TimeUnit

/**
 * Periodic background Hub sync. Sync runs in its own core session against the
 * same data directory; the UI reopens the vault on foreground to pick up changes.
 */
class SyncWorker(appContext: Context, params: WorkerParameters) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        val repo = TroveRepository(applicationContext)
        if (!repo.hasVault() || repo.hubUrl() == null) return Result.success()
        return try {
            repo.sync()
            Result.success()
        } catch (e: Exception) {
            val message = e.message ?: ""
            // Revoked/untrusted or auth failures won't be fixed by retrying; stop quietly.
            if (
                message.contains("revoked", ignoreCase = true) ||
                message.contains("not trusted", ignoreCase = true) ||
                message.contains("authentication failed", ignoreCase = true)
            ) {
                Result.success()
            } else if (runAttemptCount >= 3) {
                Result.success()
            } else {
                Result.retry()
            }
        }
    }
}

object SyncScheduler {
    private const val WORK_NAME = "trove-hub-periodic-sync"

    fun schedule(context: Context) {
        val request = PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES)
            .setConstraints(
                Constraints.Builder()
                    .setRequiredNetworkType(NetworkType.CONNECTED)
                    .build(),
            )
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
            .build()
        WorkManager.getInstance(context).enqueueUniquePeriodicWork(
            WORK_NAME,
            ExistingPeriodicWorkPolicy.KEEP,
            request,
        )
    }

    fun cancel(context: Context) {
        WorkManager.getInstance(context).cancelUniqueWork(WORK_NAME)
    }
}
