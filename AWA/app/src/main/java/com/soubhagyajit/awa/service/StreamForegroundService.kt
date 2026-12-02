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
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.soubhagyajit.awa.MainActivity
import com.soubhagyajit.awa.R

/**
 * Foreground service that declares camera (and microphone when audio is enabled)
 * service types so Android 14+ keeps both camera and microphone capture active
 * without silencing or killing the stream.
 */
class StreamForegroundService : Service() {

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        val withMic = intent?.getBooleanExtra(EXTRA_WITH_MICROPHONE, false) ?: false
        val hasMicPerm = ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.RECORD_AUDIO
        ) == PackageManager.PERMISSION_GRANTED
        val includeMic = withMic && hasMicPerm

        val notification = buildNotification(includeMic)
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
        } catch (e: Exception) {
            // Never crash the stream if OS restricts foreground start (e.g. background launch)
            Log.e(TAG, "Failed to start foreground service (includeMic=$includeMic)", e)
            stopSelf()
        }

        return START_NOT_STICKY
    }

    private fun buildNotification(withMic: Boolean): Notification {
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
        val text = if (withMic) {
            "Streaming camera and microphone"
        } else {
            "Streaming camera (video only)"
        }
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle("AWA Webcam Active")
            .setContentText(text)
            .setOngoing(true)
            .setSilent(true)
            .setContentIntent(pendingIntent)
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
            description = "Keeps camera and microphone streaming active"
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
        private const val EXTRA_WITH_MICROPHONE = "with_microphone"

        fun start(context: Context, withMicrophone: Boolean) {
            val intent = Intent(context, StreamForegroundService::class.java).apply {
                action = ACTION_START
                putExtra(EXTRA_WITH_MICROPHONE, withMicrophone)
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
