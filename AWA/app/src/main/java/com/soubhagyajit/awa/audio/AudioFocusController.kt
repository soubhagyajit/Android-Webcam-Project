package com.soubhagyajit.awa.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.util.Log
import androidx.core.content.ContextCompat

/**
 * Manages Android audio focus and call-mode transitions while RTSP microphone
 * capture is active. When a phone call or another app takes audio focus, we
 * notify the caller to mute mic audio rather than crashing the RTSP video stream.
 */
class AudioFocusController(
    context: Context,
    private val onInterruptedChanged: (interrupted: Boolean) -> Unit
) {
    private val appContext = context.applicationContext
    private val audioManager =
        appContext.getSystemService(Context.AUDIO_SERVICE) as AudioManager

    private var focusRequest: AudioFocusRequest? = null
    private var active = false
    private var focusLost = false
    private var inCallMode = false

    private val focusChangeListener = AudioManager.OnAudioFocusChangeListener { change ->
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS,
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT,
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
                Log.d(TAG, "Audio focus lost ($change); muting stream audio")
                focusLost = true
                dispatchState()
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                Log.d(TAG, "Audio focus regained; restoring stream audio")
                focusLost = false
                dispatchState()
            }
        }
    }

    private var modeListener: Any? = null

    fun start() {
        if (active) return
        active = true

        val attrs = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
            .build()
        val req = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(attrs)
            .setOnAudioFocusChangeListener(focusChangeListener)
            .build()
        focusRequest = req

        val result = runCatching { audioManager.requestAudioFocus(req) }
            .getOrDefault(AudioManager.AUDIOFOCUS_REQUEST_FAILED)
        focusLost = result != AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        inCallMode = isCallMode(audioManager.mode)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val listener = AudioManager.OnModeChangedListener { mode ->
                val callActive = isCallMode(mode)
                if (callActive != inCallMode) {
                    Log.d(TAG, "Audio mode changed to $mode (inCall=$callActive)")
                    inCallMode = callActive
                    dispatchState()
                }
            }
            modeListener = listener
            runCatching {
                audioManager.addOnModeChangedListener(
                    ContextCompat.getMainExecutor(appContext),
                    listener
                )
            }
        }

        dispatchState()
    }

    fun stop() {
        if (!active) return
        active = false
        focusRequest?.let { req ->
            runCatching { audioManager.abandonAudioFocusRequest(req) }
        }
        focusRequest = null
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            (modeListener as? AudioManager.OnModeChangedListener)?.let { listener ->
                runCatching { audioManager.removeOnModeChangedListener(listener) }
            }
        }
        modeListener = null
        focusLost = false
        inCallMode = false
    }

    val isInterrupted: Boolean
        get() = focusLost || inCallMode

    private fun isCallMode(mode: Int): Boolean =
        mode == AudioManager.MODE_RINGTONE ||
            mode == AudioManager.MODE_IN_CALL ||
            mode == AudioManager.MODE_IN_COMMUNICATION

    private fun dispatchState() {
        onInterruptedChanged(isInterrupted)
    }

    companion object {
        private const val TAG = "AWA"
    }
}
