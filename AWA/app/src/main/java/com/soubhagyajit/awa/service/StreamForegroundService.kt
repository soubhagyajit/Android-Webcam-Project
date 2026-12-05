package com.soubhagyajit.awa.service

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.soubhagyajit.awa.MainActivity
import com.soubhagyajit.awa.R

/**
 * Foreground service that declares camera (and microphone when audio is enabled)
 * service types and holds a PARTIAL_WAKE_LOCK + low-latency WifiLock so RTSP
 * video and microphone streaming continue uninterrupted when the app is
 * backgrounded or the phone screen is turned off.
 */
class StreamForegroundService : Service() {

    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                releaseLocks()
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
                return START_NOT_STICKY
            }
            ACTION_STOP_FROM_NOTIFICATION -> {
                onStopRequested?.invoke()
                releaseLocks()
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
                return START_NOT_STICKY
            }
        }

        val withMic = intent?.getBooleanExtra(EXTRA_WITH_MICROPHONE, false) ?: false
        val isStreaming = intent?.getBooleanExtra(EXTRA_IS_STREAMING, true) ?: true
        val hasMicPerm = ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.RECORD_AUDIO
        ) == PackageManager.PERMISSION_GRANTED
        val includeMic = withMic && hasMicPerm

        val notification = buildNotification(includeMic, isStreaming)
        val serviceType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            if (includeMic) {
                ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA or
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            } else {
                ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
            }
        } else {
            0
        }

        try {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, notification, serviceType)
            acquireLocks()
        } catch (e: Exception) {
            // Never crash the stream if OS restricts foreground start
            Log.e(TAG, "Failed to start foreground service (includeMic=$includeMic)", e)
            releaseLocks()
            stopSelf()
        }

        return START_STICKY
    }

    override fun onDestroy() {
        releaseLocks()
        super.onDestroy()
    }

    private fun acquireLocks() {
        if (wakeLock?.isHeld != true) {
            runCatching {
                val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
                wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "AWA:StreamWakeLock").apply {
                    setReferenceCounted(false)
                    acquire(4 * 60 * 60 * 1000L) // 4-hour safety cap
                }
            }.onFailure { Log.w(TAG, "Could not acquire PartialWakeLock", it) }
        }
        if (wifiLock?.isHeld != true) {
            runCatching {
                val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
                val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    WifiManager.WIFI_MODE_FULL_LOW_LATENCY
                } else {
                    @Suppress("DEPRECATION")
                    WifiManager.WIFI_MODE_FULL_HIGH_PERF
                }
                wifiLock = wm.createWifiLock(mode, "AWA:StreamWifiLock").apply {
                    setReferenceCounted(false)
                    acquire()
                }
            }.onFailure { Log.w(TAG, "Could not acquire WifiLock", it) }
        }
    }

    private fun releaseLocks() {
        runCatching {
            if (wakeLock?.isHeld == true) wakeLock?.release()
        }
        wakeLock = null
        runCatching {
            if (wifiLock?.isHeld == true) wifiLock?.release()
        }
        wifiLock = null
    }

    private fun buildNotification(withMic: Boolean, isStreaming: Boolean): Notification {
        ensureChannel()
        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val pendingIntent = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val stopIntent = Intent(this, StreamForegroundService::class.java).apply {
            action = ACTION_STOP_FROM_NOTIFICATION
        }
        val stopPendingIntent = PendingIntent.getService(
            this,
            1,
            stopIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val text = when {
            !isStreaming -> "Webcam server ready in background (screen-off supported)"
            withMic -> "Streaming camera & microphone (runs with screen off)"
            else -> "Streaming camera — video only (runs with screen off)"
        }
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle("AWA Webcam Active")
            .setContentText(text)
            .setOngoing(true)
            .setSilent(true)
            .setContentIntent(pendingIntent)
            .addAction(0, "Stop", stopPendingIntent)
            .build()
    }

    private fun ensureChannel() {
        val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (manager.getNotificationChannel(CHANNEL_ID) != null) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            "Webcam Streaming",
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = "Keeps camera and microphone streaming active with screen off"
            setShowBadge(false)
        }
        manager.createNotificationChannel(channel)
    }

    companion object {
        private const val TAG = "AWA"
        private const val CHANNEL_ID = "awa_stream_channel"
        private const val NOTIFICATION_ID = 1001
        private const val ACTION_START = "com.soubhagyajit.awa.action.START_STREAM_FGS"
        private const val ACTION_STOP = "com.soubhagyajit.awa.action.STOP_STREAM_FGS"
        private const val ACTION_STOP_FROM_NOTIFICATION = "com.soubhagyajit.awa.action.STOP_FROM_NOTIF"
        private const val EXTRA_WITH_MICROPHONE = "with_microphone"
        private const val EXTRA_IS_STREAMING = "is_streaming"

        @Volatile
        var onStopRequested: (() -> Unit)? = null

        fun start(context: Context, withMicrophone: Boolean, isStreaming: Boolean = true) {
            val intent = Intent(context, StreamForegroundService::class.java).apply {
                action = ACTION_START
                putExtra(EXTRA_WITH_MICROPHONE, withMicrophone)
                putExtra(EXTRA_IS_STREAMING, isStreaming)
            }
            try {
                ContextCompat.startForegroundService(context, intent)
            } catch (e: Exception) {
                Log.w(TAG, "Could not start StreamForegroundService", e)
            }
        }

        fun stop(context: Context) {
            val intent = Intent(context, StreamForegroundService::class.java).apply {
                action = ACTION_STOP
            }
            runCatching { context.stopService(intent) }
        }
    }
}
