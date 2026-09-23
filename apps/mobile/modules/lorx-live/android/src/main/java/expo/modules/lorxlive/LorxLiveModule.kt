package expo.modules.lorxlive

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import expo.modules.interfaces.permissions.Permissions
import expo.modules.kotlin.Promise
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import expo.modules.kotlin.records.Field
import expo.modules.kotlin.records.Record

/** What the island shows for a run, as the JS side computes it (see src/live/activity.ts). */
class LiveState : Record {
  @Field var key: String = "run"
  @Field var title: String = ""
  @Field var text: String = ""
  @Field var sub: String = ""
  /** The status-bar chip on Android 16 (the island's trailing "42%" / "passed"). */
  @Field var chip: String = ""
  /** 0..1 */
  @Field var progress: Double = 0.0
  /** One segment per job, as the island's .jobs row draws them. */
  @Field var segments: Int = 1
  @Field var done: Boolean = false
  /** When the run started, epoch ms: drives the notification's own elapsed-time chronometer. */
  @Field var startedAt: Double = 0.0
  /** Deep link opened by a tap, e.g. lorx://run */
  @Field var url: String = ""
  @Field var action: String = ""
  @Field var accent: String = "#008d51"
  /** How long a finished run stays up before it clears itself (the design: 7 s). */
  @Field var timeoutMs: Double = 0.0
}

/**
 * The Android counterpart of the iOS Live Activity: an ongoing progress notification.
 * On Android 16 it is a Live Update (ProgressStyle with one segment per job, promoted to the
 * status-bar chip); earlier versions get the same content with a plain progress bar.
 */
class LorxLiveModule : Module() {
  private val context: Context
    get() = appContext.reactContext ?: throw IllegalStateException("No React context")

  override fun definition() = ModuleDefinition {
    Name("LorxLive")

    Function("isSupported") { true }

    AsyncFunction("getPermissionAsync") { promise: Promise ->
      if (Build.VERSION.SDK_INT < 33) {
        promise.resolve(mapOf("status" to if (NotificationManagerCompat.from(context).areNotificationsEnabled()) "granted" else "denied", "granted" to NotificationManagerCompat.from(context).areNotificationsEnabled(), "canAskAgain" to false, "expires" to "never"))
      } else {
        Permissions.getPermissionsWithPermissionsManager(appContext.permissions, promise, Manifest.permission.POST_NOTIFICATIONS)
      }
    }

    AsyncFunction("requestPermissionAsync") { promise: Promise ->
      if (Build.VERSION.SDK_INT < 33) {
        val on = NotificationManagerCompat.from(context).areNotificationsEnabled()
        promise.resolve(mapOf("status" to if (on) "granted" else "denied", "granted" to on, "canAskAgain" to false, "expires" to "never"))
      } else {
        Permissions.askForPermissionsWithPermissionsManager(appContext.permissions, promise, Manifest.permission.POST_NOTIFICATIONS)
      }
    }

    /** Whether the system will promote it to a Live Update (Android 16+, and the user has not turned it off). */
    Function("canPostPromoted") {
      if (Build.VERSION.SDK_INT >= 36) context.getSystemService(NotificationManager::class.java).canPostPromotedNotifications() else false
    }

    Function("show") { state: LiveState -> show(state) }

    Function("dismiss") { key: String -> NotificationManagerCompat.from(context).cancel(TAG, key.hashCode()) }
  }

  private fun ensureChannel() {
    if (Build.VERSION.SDK_INT < 26) return
    val nm = context.getSystemService(NotificationManager::class.java)
    if (nm.getNotificationChannel(CHANNEL) != null) return
    // LOW: no sound or heads-up on every update, and still eligible for promotion (MIN is not)
    nm.createNotificationChannel(
      NotificationChannel(CHANNEL, "Live runs", NotificationManager.IMPORTANCE_LOW).apply {
        description = "Progress of the runs and agent sessions you are watching"
        setShowBadge(false)
      }
    )
  }

  private fun show(s: LiveState): Boolean {
    val ctx = context
    if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return false
    ensureChannel()

    val accent = runCatching { Color.parseColor(s.accent) }.getOrDefault(Color.parseColor("#008d51"))
    val open = s.url.takeIf { it.isNotEmpty() }?.let { url ->
      val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).setPackage(ctx.packageName).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
      PendingIntent.getActivity(ctx, s.key.hashCode(), intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }

    val max = 1000
    val at = (s.progress.coerceIn(0.0, 1.0) * max).toInt()
    val n = s.segments.coerceAtLeast(1)
    // one segment per job, the island's .jobs row; the system dims the part not yet reached
    val style = NotificationCompat.ProgressStyle()
      .setStyledByProgress(true)
      .setProgressSegments((0 until n).map { i -> NotificationCompat.ProgressStyle.Segment(max / n + if (i < max % n) 1 else 0).setColor(accent) })
      .setProgress(at)

    val b = NotificationCompat.Builder(ctx, CHANNEL)
      .setSmallIcon(R.drawable.lorx_live_actions)
      .setContentTitle(s.title)
      .setContentText(s.text)
      .setSubText(s.sub.takeIf { it.isNotEmpty() })
      .setCategory(NotificationCompat.CATEGORY_PROGRESS)
      .setOnlyAlertOnce(true)
      .setSilent(true)
      .setColor(accent)
      .setContentIntent(open)
      .setStyle(style)
      .setShortCriticalText(s.chip.takeIf { it.isNotEmpty() })
      .setOngoing(!s.done)
      .setAutoCancel(s.done)
      .setRequestPromotedOngoing(!s.done)

    if (!s.done && s.startedAt > 0) b.setWhen(s.startedAt.toLong()).setUsesChronometer(true).setShowWhen(true)
    else b.setShowWhen(false)
    if (s.done && s.timeoutMs > 0) b.setTimeoutAfter(s.timeoutMs.toLong())
    if (open != null && s.action.isNotEmpty()) b.addAction(0, s.action, open)

    NotificationManagerCompat.from(ctx).notify(TAG, s.key.hashCode(), b.build())
    return true
  }

  companion object {
    private const val CHANNEL = "lorx-live"
    private const val TAG = "lorx-live"
  }
}
