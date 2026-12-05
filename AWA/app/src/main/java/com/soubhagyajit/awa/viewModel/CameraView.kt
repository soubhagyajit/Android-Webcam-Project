package com.soubhagyajit.awa.viewModel

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.graphics.Rect
import android.graphics.SurfaceTexture
import android.graphics.YuvImage
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.media.CamcorderProfile
import android.media.MediaRecorder
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.util.Size
import android.view.MotionEvent
import android.view.View
import androidx.camera.camera2.interop.Camera2CameraControl
import androidx.camera.camera2.interop.Camera2CameraInfo
import androidx.camera.camera2.interop.CaptureRequestOptions
import androidx.camera.camera2.interop.ExperimentalCamera2Interop
import androidx.camera.core.AspectRatio
import androidx.camera.core.CameraInfo
import androidx.camera.core.CameraSelector
import androidx.camera.core.FocusMeteringAction
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.core.SurfaceOrientedMeteringPointFactory
import androidx.camera.core.resolutionselector.AspectRatioStrategy
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.pedro.common.ConnectChecker
import com.pedro.encoder.utils.CodecUtil
import com.pedro.library.view.OpenGlView
import com.pedro.rtspserver.RtspServerCamera2
import com.pedro.rtspserver.server.ClientListener
import com.pedro.rtspserver.server.ServerClient
import com.soubhagyajit.awa.audio.AudioFocusController
import com.soubhagyajit.awa.server.AwaDiscovery
import com.soubhagyajit.awa.server.VideoStreamServer
import com.soubhagyajit.awa.service.StreamForegroundService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.SocketException
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs

private const val RTSP_CAMERA_RESTART_DELAY_MS = 1_000L
private const val RTSP_NO_VIEWER_TIMEOUT_MS = 8_000L
private const val RTSP_LAST_VIEWER_GRACE_MS = 2_000L

class CameraViewModel : ViewModel() {

    enum class StreamMode(val label: String) {
        MJPEG("MJPEG"),
        H264_RTSP("H.264 (RTSP)")
    }

    /** A stream size. The available ones are read from the camera (see queryResolutions). */
    data class StreamResolution(val size: Size) {
        val key: String get() = "${size.width}x${size.height}"

        val label: String
            get() = when (size.width to size.height) {
                640 to 480 -> "$key (480p)"
                1280 to 720 -> "$key (720p)"
                1920 to 1080 -> "$key (1080p)"
                3840 to 2160 -> "$key (4K)"
                else -> key
            }

        /** CameraX only understands 4:3 and 16:9, so use whichever is closer. */
        val aspectRatio: Int
            get() {
                val r = size.width.toFloat() / size.height
                return if (abs(r - 4f / 3f) <= abs(r - 16f / 9f)) AspectRatio.RATIO_4_3 else AspectRatio.RATIO_16_9
            }

        companion object {
            val P720 = StreamResolution(Size(1280, 720))
            val P1080 = StreamResolution(Size(1920, 1080))
            // Used only until the camera has been queried, or if the query fails
            val FALLBACK = listOf(StreamResolution(Size(640, 480)), P720, P1080)
        }
    }

    enum class FocusMode { AUTO, MANUAL }

    data class CameraSettings(
        val resolution: StreamResolution = StreamResolution.P720,
        // CHANGED: resolutions the bound camera can actually deliver in MJPEG (CameraX) mode.
        // Defaults to everything until the first bindCamera() computes the real list.
        val supportedResolutions: List<StreamResolution> = StreamResolution.FALLBACK,
        // Size of the frames the camera is really delivering (null until the first frame arrives)
        val activeSize: Size? = null,
        // Correction for cameras whose 1080p output is stretched. 1.0 = off.
        // >1: image looks too wide (zoom vertically). <1: image looks too narrow (zoom horizontally).
        // Only applied while 1080p is selected.
        val stretchFix: Float = 1f,
        val lensFacing: Int = CameraSelector.LENS_FACING_BACK,
        val focusMode: FocusMode = FocusMode.AUTO,
        val focusDistance: Float = 0f, // 0.0 = infinity, 1.0 = closest
        val exposureIndex: Int = 0,
        val exposureRange: IntRange = 0..0,
        val jpegQuality: Int = 80,
        val hasFlashUnit: Boolean = false,
        val isFlashEnabled: Boolean = false,
        val zoom: Float = 1.0f,
        val zoomMin: Float = 1.0f,
        val zoomMax: Float = 1.0f,
    )

    @Volatile
    var currentFrame: ByteArray? = null
        private set

    // Diagnostics: how many frames the camera/analyzer produces (only touched on the analyzer thread)
    @Volatile private var lastReportedSize: Size? = null
    private var analyzerFrames = 0
    private var analyzerBusyNs = 0L
    private var analyzerWindowStart = System.nanoTime()
    @Volatile private var measuredMjpegFps: Float? = null
    private var cpuSampleTotal: Long? = null
    private var cpuSampleBusy: Long? = null

    private var mjpegCamera: androidx.camera.core.Camera? = null
    private var rtspCamera: RtspServerCamera2? = null
    private var rtspStartRunnable: Runnable? = null
    private var rtspIdleStopRunnable: Runnable? = null
    private var rtspStoppedAtMs = 0L
    private var rtspWakeServerSocket: ServerSocket? = null
    private var rtspWakeThread: Thread? = null
    private var rtspWakeRetryRunnable: Runnable? = null
    private var rtspWakeRequested = false
    private var appContext: Context? = null
    private var lifecycleOwner: LifecycleOwner? = null
    private var previewView: PreviewView? = null

    private val _isPreviewActive = mutableStateOf(false)
    val isPreviewActive: State<Boolean> = _isPreviewActive

    private val _isServerRunning = mutableStateOf(true)
    val isServerRunning: State<Boolean> = _isServerRunning

    private val _showLocalPreview = mutableStateOf(false)
    val showLocalPreview: State<Boolean> = _showLocalPreview
    private var localPreviewPinned = false
    private var hidePreviewRunnable: Runnable? = null
    private val previewPeekDurationMs = 50000L

    private val _streamMode = mutableStateOf(StreamMode.H264_RTSP)
    val streamMode: State<StreamMode> = _streamMode

    private val _wirelessDiscoveryEnabled = mutableStateOf(true)
    val wirelessDiscoveryEnabled: State<Boolean> = _wirelessDiscoveryEnabled
    private val _statisticsEnabled = mutableStateOf(true)
    val statisticsEnabled: State<Boolean> = _statisticsEnabled
    private val _lowLatencyMode = mutableStateOf(true)
    val lowLatencyMode: State<Boolean> = _lowLatencyMode
    private val _backgroundStreamingEnabled = mutableStateOf(true)
    val backgroundStreamingEnabled: State<Boolean> = _backgroundStreamingEnabled

    private val _audioEnabled = mutableStateOf(false)
    val audioEnabled: State<Boolean> = _audioEnabled
    private val _audioMuted = mutableStateOf(false)
    val audioMuted: State<Boolean> = _audioMuted
    private val _hasAudioPermission = mutableStateOf(false)
    val hasAudioPermission: State<Boolean> = _hasAudioPermission
    private val _audioInterrupted = mutableStateOf(false)
    val audioInterrupted: State<Boolean> = _audioInterrupted
    private var audioFocusController: AudioFocusController? = null
    private var rtspAudioPrepared = false

    // Galaxy J6 (SM-J600*) delivers 1080p squeezed from the 4:3 sensor, so start with 16:9 / 4:3.
    // Adjustable at runtime from the settings panel.
    private fun defaultStretchFix(): Float =
        if (Build.MODEL.startsWith("SM-J600")) 4f / 3f else 1f

    private val _settings = mutableStateOf(CameraSettings(stretchFix = defaultStretchFix()))
    val settings: State<CameraSettings> = _settings

    private val jpegViewerCount = AtomicInteger(0)
    @Volatile private var hasActiveClient = false
    private val mainHandler = Handler(Looper.getMainLooper())
    private var cameraProvider: ProcessCameraProvider? = null
    private var cameraExecutor: ExecutorService? = null
    private var mjpegBindGeneration = 0

    private var openGlView: OpenGlView? = null
    private val rtspPort = 8554
    private val rtspBitrate = 16_000_000 // 16 Mbps default
    private val rtspAudioBitrate = 128_000 // 128 kbps AAC-LC
    private val rtspAudioSampleRate = 48_000 // 48 kHz mono

    /** Resolutions offered for the current camera and stream mode (kept up to date by refreshResolutions). */
    private fun resolutionsForCurrentMode(): List<StreamResolution> = _settings.value.supportedResolutions

    private fun isUsableSize(s: Size): Boolean {
        if (s.width < 640 || s.width > 3840 || s.height <= 0) return false
        val r = s.width.toFloat() / s.height
        return abs(r - 4f / 3f) < 0.02f || abs(r - 16f / 9f) < 0.02f
    }

    /**
     * Reads the sizes this camera can output, smallest first. Only 4:3 and 16:9 sizes that are at
     * least 640 wide are kept, because those are the shapes CameraX can be asked for.
     * Preview and video-recording sizes are always included, so sizes that are only offered for
     * video (for example 1080p on older phones) still show up.
     */
    private fun queryResolutions(lensFacing: Int, forRtsp: Boolean): List<StreamResolution> {
        val ctx = appContext ?: return StreamResolution.FALLBACK
        return try {
            val manager = ctx.getSystemService(Context.CAMERA_SERVICE) as CameraManager
            val wanted = if (lensFacing == CameraSelector.LENS_FACING_BACK)
                CameraMetadata.LENS_FACING_BACK else CameraMetadata.LENS_FACING_FRONT
            val id = manager.cameraIdList.firstOrNull {
                manager.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == wanted
            } ?: return StreamResolution.FALLBACK
            val map = manager.getCameraCharacteristics(id)
                .get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
                ?: return StreamResolution.FALLBACK

            val preview = map.getOutputSizes(SurfaceTexture::class.java)?.toList().orEmpty()
            val video = map.getOutputSizes(MediaRecorder::class.java)?.toList().orEmpty()
            val yuv = map.getOutputSizes(ImageFormat.YUV_420_888)?.toList().orEmpty()
            val hwLevel = manager.getCameraCharacteristics(id)
                .get(CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL)
            Log.d(
                "AWA",
                "Camera2 sizes id=$id hwLevel=$hwLevel (0=LIMITED 1=FULL 2=LEGACY 3=LEVEL_3)\n" +
                        "  preview=${preview.joinToString()}\n  video=${video.joinToString()}\n  yuv=${yuv.joinToString()}"
            )

            // The camera lists sizes it cannot stream (for example 4128x3096 on a LIMITED camera).
            // The largest size it can stream alongside a preview is its biggest camcorder profile
            // (CameraX's "RECORD" size), so use that as the upper limit.
            val recordMax: Size? = try {
                val camId = id.toInt()
                if (CamcorderProfile.hasProfile(camId, CamcorderProfile.QUALITY_HIGH)) {
                    CamcorderProfile.get(camId, CamcorderProfile.QUALITY_HIGH)
                        ?.let { Size(it.videoFrameWidth, it.videoFrameHeight) }
                } else null
            } catch (e: Exception) {
                null
            }
            val maxArea = recordMax?.let { it.width * it.height } ?: Int.MAX_VALUE
            Log.d("AWA", "Largest streamable size (camcorder profile): $recordMax")

            val raw = HashSet<Size>()
            raw.addAll(preview)
            raw.addAll(video)
            if (!forRtsp) raw.addAll(yuv)

            val list = raw.filter { isUsableSize(it) && it.width * it.height <= maxArea }
                .map { StreamResolution(it) }
                .sortedBy { it.size.width * it.size.height }
            Log.d(
                "AWA",
                "Resolutions (${if (lensFacing == CameraSelector.LENS_FACING_BACK) "back" else "front"}, " +
                        "${if (forRtsp) "RTSP" else "MJPEG"}): ${list.joinToString { it.key }}"
            )
            list.ifEmpty { StreamResolution.FALLBACK }
        } catch (e: Exception) {
            Log.e("AWA", "Could not read camera resolutions", e)
            StreamResolution.FALLBACK
        }
    }

    /** Re-reads the resolution list for the current camera and mode, and keeps the selection valid. */
    private fun refreshResolutions() {
        val list = queryResolutions(
            _settings.value.lensFacing,
            _streamMode.value == StreamMode.H264_RTSP
        )
        val current = _settings.value.resolution
        // Don't change the size under a running RTSP stream
        val chosen = if (current in list || rtspCamera != null) {
            current
        } else {
            val area = current.size.width * current.size.height
            list.minByOrNull { abs(it.size.width * it.size.height - area) } ?: current
        }
        _settings.value = _settings.value.copy(supportedResolutions = list, resolution = chosen)
    }

    fun initialize(context: Context) {
        appContext = context.applicationContext
        refreshResolutions()

        // 1. Viewer Connection Callbacks
        VideoStreamServer.onUserConnected = {
            jpegViewerCount.incrementAndGet()
        }

        VideoStreamServer.onUserDisconnected = {
            jpegViewerCount.updateAndGet { (it - 1).coerceAtLeast(0) }
        }

        VideoStreamServer.onClientActivityChanged = { active ->
            mainHandler.post {
                // Activity events can be queued while Camera2 is stopping. Read
                // the current lease map when handling the event so an old
                // inactive notification cannot tear down a newly reacquired feed.
                val shouldBeActive = VideoStreamServer.hasActiveActivityClients
                if (active != shouldBeActive) {
                    Log.d("AWA", "Activity callback stale (event=$active current=$shouldBeActive)")
                }
                if (shouldBeActive) {
                    val wasActive = hasActiveClient
                    hasActiveClient = true
                    if (!_isServerRunning.value) return@post
                    if (_streamMode.value == StreamMode.H264_RTSP) {
                        startRtspWakeListener()
                        if (localPreviewPinned && rtspCamera == null) scheduleRtspCameraStart()
                    } else if (!wasActive || mjpegCamera == null) {
                        startActiveStream()
                    }
                } else {
                    if (!hasActiveClient) return@post
                    hasActiveClient = false
                    if (!_isServerRunning.value) return@post
                    if (_streamMode.value == StreamMode.H264_RTSP) {
                        val viewerCount = rtspCamera?.getStreamClient()?.getNumClients() ?: 0
                        if (viewerCount == 0 && !localPreviewPinned) {
                            stopRtspCamera()
                            startRtspWakeListener()
                        }
                    } else if (!localPreviewPinned) {
                        stopActiveStream()
                    }
                }
            }
        }

        // 2. Features Provider
        VideoStreamServer.featuresProvider = {
            val s = _settings.value
            val currentMode = _streamMode.value
            val maxZoom = getMaxZoom()
            val minZoom = getMinZoom()
            VideoStreamServer.FeaturesResponse(
                // CHANGED: only advertise resolutions the camera can really deliver
                resolutions = resolutionsForCurrentMode().map { it.key },
                manual_focus = true,
                exposure_lower = s.exposureRange.first,
                exposure_upper = s.exposureRange.last,
                stream_protocol = currentMode,
                server_port = 8080, // TODO - Give users option to modify it
                zoom_max = maxZoom,
                zoom_min = minZoom,
                has_zoom = maxZoom > minZoom,
                rtsp_port = if (currentMode == StreamMode.H264_RTSP) rtspPort else null
            )
        }

        // 3. Settings Provider
        VideoStreamServer.settingsProvider = {
            val s = _settings.value
            val streamSize = if (_streamMode.value == StreamMode.H264_RTSP) {
                val width = rtspCamera?.streamWidth ?: 0
                val height = rtspCamera?.streamHeight ?: 0
                if (width > 0 && height > 0) Size(width, height) else s.resolution.size
            } else {
                s.activeSize ?: s.resolution.size
            }
            VideoStreamServer.SettingsResponse(
                camera = if (s.lensFacing == CameraSelector.LENS_FACING_BACK) "back" else "front",
                // Use the active CameraX analysis size for MJPEG and the RootEncoder size for RTSP.
                resolution_str = "${streamSize.width}x${streamSize.height}",
                zoom = s.zoom,
                flash = s.isFlashEnabled,
                exposure_index = s.exposureIndex,
                focus_mode = if (s.focusMode == FocusMode.AUTO) 0 else 1,
                focus_distance = s.focusDistance*1000,
                stream_quality = s.jpegQuality,
                has_flash_unit = s.hasFlashUnit,
            )
        }

        VideoStreamServer.statsProvider = {
            if (!_statisticsEnabled.value) {
                VideoStreamServer.StatsResponse(null, null, null, null, null, null)
            } else {
            val cpuSnapshot = runCatching {
                val cpuLine = File("/proc/stat").useLines { lines -> lines.firstOrNull() }
                    ?: throw IllegalStateException("CPU statistics are unavailable")
                val values = cpuLine.trim().split(Regex("\\s+")).drop(1).map(String::toLong)
                if (values.size < 4) throw IllegalStateException("CPU statistics are incomplete")
                val total = values.sum()
                val idle = values[3] + (values.getOrNull(4) ?: 0L)
                total to (total - idle)
            }.getOrNull()
            val cpuPercent = synchronized(this) {
                val previousTotal = cpuSampleTotal
                val previousBusy = cpuSampleBusy
                cpuSampleTotal = cpuSnapshot?.first
                cpuSampleBusy = cpuSnapshot?.second
                if (cpuSnapshot == null || previousTotal == null || previousBusy == null) {
                    null
                } else {
                    val totalDelta = (cpuSnapshot.first - previousTotal).coerceAtLeast(0L)
                    val busyDelta = (cpuSnapshot.second - previousBusy).coerceAtLeast(0L)
                    if (totalDelta == 0L) null else
                        (busyDelta.toDouble() / totalDelta * 100.0).coerceIn(0.0, 100.0).toFloat()
                }
            }
            val batteryInfo = appContext
                ?.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
            val batteryTempC = batteryInfo
                ?.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, -1)
                ?.takeIf { it >= 0 }
                ?.div(10f)
            val batteryLevel = batteryInfo?.let { intent ->
                val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
                val scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, -1)
                if (level >= 0 && scale > 0) (level * 100f / scale).toInt().coerceIn(0, 100) else null
            }
            val batteryStatus = batteryInfo?.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
            val isCharging = batteryStatus?.let { it == BatteryManager.BATTERY_STATUS_CHARGING }
            val rtspCameraActive = _streamMode.value == StreamMode.H264_RTSP && rtspCamera != null
            VideoStreamServer.StatsResponse(
                mobile_cpu_percent = cpuPercent,
                mobile_battery_temp_c = batteryTempC,
                mobile_battery_level_percent = batteryLevel,
                mobile_is_charging = isCharging,
                mobile_fps = if (_streamMode.value == StreamMode.MJPEG) measuredMjpegFps
                    else if (rtspCameraActive) 30f else null,
                mobile_bandwidth_mbps = if (_streamMode.value == StreamMode.MJPEG)
                    VideoStreamServer.currentMjpegBandwidthMbps()
                    else VideoStreamServer.currentRtspBandwidthMbps()
            )
            }
        }

        // 4. Remote Control Settings Callback
        VideoStreamServer.onSettingsUpdated = { update ->
            val isRtspActive = _streamMode.value == StreamMode.H264_RTSP && rtspCamera != null
            val requestedRes = update.resolution_str?.let { rs ->
                resolutionsForCurrentMode().find { it.key == rs }
            }

            if (update.resolution_str != null && isRtspActive) {
                "Cannot change resolution while RTSP stream is active. Stop the stream first."
            } else if (update.resolution_str != null && requestedRes == null) {
                // Reject sizes this camera does not offer
                "Resolution ${update.resolution_str} is not supported by this camera."
            } else {
                viewModelScope.launch(Dispatchers.Main) {
                    update.switchCamera?.let { if (it) switchCamera() }

                    update.autofocus?.let { enable ->
                        if (enable) {
                            _settings.value = _settings.value.copy(focusMode = FocusMode.AUTO)
                            cancelFocusAndMetering()
                        }
                    }
                    update.focus_distance?.let { dist ->
                        _settings.value = _settings.value.copy(focusMode = FocusMode.MANUAL)
                        val normalized = (dist.coerceIn(1f, 1000f) - 1f) / 999f
                        setFocusDistance(normalized)
                    }
                    update.focus_mode?.let {mode ->
                        Log.d("AWA","$mode")
                        if (mode == 1 ){
                            _settings.value = _settings.value.copy(focusMode = FocusMode.MANUAL)
                        }
                        else if (mode == 0){
                            _settings.value = _settings.value.copy(focusMode = FocusMode.AUTO)
                            cancelFocusAndMetering()
                        }
                    }
                    update.exposure_index?.let { setExposure(it) }

                    update.flash?.let { enable ->
                        if (_streamMode.value == StreamMode.MJPEG && mjpegCamera?.cameraInfo?.hasFlashUnit() == false) {
                            return@let
                        }
                        _settings.value = _settings.value.copy(isFlashEnabled = enable)
                        applyFlash(enable)
                    }

                    update.zoom?.let { setZoom(it) }

                    requestedRes?.let { setResolution(it) }
                    update.camera?.let { state ->
                        val requestedFacing = if (state == "back") CameraSelector.LENS_FACING_BACK else CameraSelector.LENS_FACING_FRONT
                        if (_settings.value.lensFacing != requestedFacing) {
                            setCameraFacing(back = state == "back")
                        }
                    }
                    update.stream_quality?.let { value ->
                        _settings.value = _settings.value.copy(jpegQuality = value.coerceIn(10, 100))
                    }
                }
                null
            }
        }

        VideoStreamServer.audioProvider = {
            VideoStreamServer.AudioStateResponse(
                enabled = _audioEnabled.value && _hasAudioPermission.value,
                muted = _audioMuted.value,
                permission_granted = _hasAudioPermission.value,
                supported_in_mode = _streamMode.value == StreamMode.H264_RTSP
            )
        }

        VideoStreamServer.onAudioUpdated = { update ->
            val wantsEnable = update.enabled == true
            if (wantsEnable && !hasRecordAudioPermission()) {
                "RECORD_AUDIO permission has not been granted on the phone."
            } else {
                viewModelScope.launch(Dispatchers.Main) {
                    update.enabled?.let { setAudioEnabled(it) }
                    update.muted?.let { setAudioMuted(it) }
                }
                null
            }
        }

        VideoStreamServer.start(8080)
        val preferences = context.applicationContext.getSharedPreferences("awa_settings", Context.MODE_PRIVATE)
        val savedMode = preferences.getString("stream_mode", StreamMode.H264_RTSP.name)
        _streamMode.value = runCatching { StreamMode.valueOf(savedMode ?: StreamMode.H264_RTSP.name) }
            .getOrDefault(StreamMode.H264_RTSP)
        _wirelessDiscoveryEnabled.value = preferences.getBoolean("wireless_discovery_enabled", true)
        _statisticsEnabled.value = preferences.getBoolean("statistics_enabled", true)
        _lowLatencyMode.value = preferences.getBoolean("low_latency_mode", true)
        _backgroundStreamingEnabled.value = preferences.getBoolean("background_streaming_enabled", true)
        val micGranted = hasRecordAudioPermission()
        _hasAudioPermission.value = micGranted
        // Default microphone audio to ON once RECORD_AUDIO permission is granted,
        // unless the user explicitly turned it off in settings.
        _audioEnabled.value = if (preferences.contains("audio_enabled")) {
            preferences.getBoolean("audio_enabled", true) && micGranted
        } else {
            micGranted
        }
        _audioMuted.value = preferences.getBoolean("audio_muted", false)
        refreshResolutions()
        StreamForegroundService.onStopRequested = {
            mainHandler.post {
                if (_isServerRunning.value) toggleServer()
            }
        }
        if (_wirelessDiscoveryEnabled.value) {
            AwaDiscovery.register(context.applicationContext, 8080, _streamMode.value.name)
        }
        if (_isServerRunning.value && _streamMode.value == StreamMode.H264_RTSP) {
            startRtspWakeListener()
            if (_backgroundStreamingEnabled.value) {
                StreamForegroundService.start(
                    context.applicationContext,
                    withMicrophone = shouldStreamAudio(),
                    isStreaming = false
                )
            }
        }
    }

    private fun hasRecordAudioPermission(): Boolean {
        val ctx = appContext ?: return false
        return ContextCompat.checkSelfPermission(
            ctx,
            Manifest.permission.RECORD_AUDIO
        ) == PackageManager.PERMISSION_GRANTED
    }

    /** Called by UI after runtime permission result or resume. */
    fun refreshAudioPermission(enableIfGranted: Boolean = false) {
        val granted = hasRecordAudioPermission()
        val wasGranted = _hasAudioPermission.value
        _hasAudioPermission.value = granted
        val prefs = appContext?.getSharedPreferences("awa_settings", Context.MODE_PRIVATE)
        if (!granted) {
            if (_audioEnabled.value) {
                _audioEnabled.value = false
                if (_streamMode.value == StreamMode.H264_RTSP && rtspCamera != null) {
                    restartRtspCamera("audio permission revoked")
                }
            }
            return
        }
        if (enableIfGranted || (!wasGranted && prefs?.contains("audio_enabled") == false)) {
            setAudioEnabled(true)
        }
    }

    fun setAudioEnabled(enabled: Boolean) {
        val prefs = appContext?.getSharedPreferences("awa_settings", Context.MODE_PRIVATE)
        if (enabled && !hasRecordAudioPermission()) {
            _hasAudioPermission.value = false
            _audioEnabled.value = false
            return
        }
        val changed = _audioEnabled.value != enabled
        _audioEnabled.value = enabled
        prefs?.edit()?.putBoolean("audio_enabled", enabled)?.apply()
        if (changed && _streamMode.value == StreamMode.H264_RTSP && rtspCamera != null) {
            // Restart RTSP so the SDP adds/removes the AAC track cleanly.
            restartRtspCamera("audio enabled=$enabled")
        }
    }

    fun setAudioMuted(muted: Boolean) {
        _audioMuted.value = muted
        appContext?.getSharedPreferences("awa_settings", Context.MODE_PRIVATE)
            ?.edit()?.putBoolean("audio_muted", muted)?.apply()
        applyAudioMuteState()
    }

    fun toggleAudioMuted() {
        setAudioMuted(!_audioMuted.value)
    }

    private fun shouldStreamAudio(): Boolean =
        _audioEnabled.value && hasRecordAudioPermission()

    private fun applyAudioMuteState() {
        val cam = rtspCamera ?: return
        if (!rtspAudioPrepared) return
        val shouldMute = _audioMuted.value || _audioInterrupted.value
        runCatching {
            if (shouldMute) {
                cam.disableAudio()
            } else {
                cam.enableAudio()
            }
        }.onFailure {
            Log.w("AWA", "Failed to apply RTSP audio mute=$shouldMute", it)
        }
    }

    fun setWirelessDiscoveryEnabled(enabled: Boolean) {
        _wirelessDiscoveryEnabled.value = enabled
        appContext?.getSharedPreferences("awa_settings", Context.MODE_PRIVATE)
            ?.edit()?.putBoolean("wireless_discovery_enabled", enabled)?.apply()
        if (enabled) {
            appContext?.let { AwaDiscovery.register(it, 8080, _streamMode.value.name) }
        } else {
            AwaDiscovery.unregister()
        }
    }

    fun setStatisticsEnabled(enabled: Boolean) {
        _statisticsEnabled.value = enabled
        appContext?.getSharedPreferences("awa_settings", Context.MODE_PRIVATE)
            ?.edit()?.putBoolean("statistics_enabled", enabled)?.apply()
    }

    fun setLowLatencyMode(enabled: Boolean) {
        val changed = _lowLatencyMode.value != enabled
        _lowLatencyMode.value = enabled
        appContext?.getSharedPreferences("awa_settings", Context.MODE_PRIVATE)
            ?.edit()?.putBoolean("low_latency_mode", enabled)?.apply()
        if (changed && _streamMode.value == StreamMode.H264_RTSP && rtspCamera != null) {
            restartRtspCamera("low_latency_mode=$enabled")
        }
    }

    fun setBackgroundStreamingEnabled(enabled: Boolean) {
        _backgroundStreamingEnabled.value = enabled
        appContext?.getSharedPreferences("awa_settings", Context.MODE_PRIVATE)
            ?.edit()?.putBoolean("background_streaming_enabled", enabled)?.apply()
        val ctx = appContext ?: return
        if (enabled && _isServerRunning.value) {
            StreamForegroundService.start(
                ctx,
                withMicrophone = shouldStreamAudio(),
                isStreaming = rtspCamera != null || mjpegCamera != null
            )
        } else if (!enabled && rtspCamera == null && mjpegCamera == null) {
            StreamForegroundService.stop(ctx)
        }
    }

    /** Capped low-latency bitrate by resolution to avoid Wi-Fi bufferbloat. */
    private fun lowLatencyBitrateFor(size: Size): Int {
        val pixels = size.width * size.height
        return when {
            pixels >= 3840 * 2160 -> 10_000_000
            pixels >= 1920 * 1080 -> 6_000_000
            pixels >= 1280 * 720 -> 4_000_000
            else -> 2_500_000
        }
    }

    // --- Unified start/stop ---
    fun toggleServer() {
        if (_isServerRunning.value) {
            _isServerRunning.value = false
            stopActiveStream()
            appContext?.let { StreamForegroundService.stop(it) }
        } else {
            _isServerRunning.value = true
            if (_streamMode.value == StreamMode.H264_RTSP) {
                startRtspWakeListener()
                if (_backgroundStreamingEnabled.value) {
                    appContext?.let {
                        StreamForegroundService.start(it, withMicrophone = shouldStreamAudio(), isStreaming = false)
                    }
                }
            } else if (hasActiveClient) {
                startActiveStream()
            }
        }
    }

    fun setStreamMode(mode: StreamMode) {
        if (_streamMode.value == mode) return
        val wasRunning = _isServerRunning.value
        val wasPreviewPinned = localPreviewPinned

        if (wasRunning) stopActiveStream()
        if (mode != StreamMode.MJPEG) {
            previewView = null
        }
        _streamMode.value = mode
        appContext?.getSharedPreferences("awa_settings", Context.MODE_PRIVATE)
            ?.edit()?.putString("stream_mode", mode.name)?.apply()
        refreshResolutions()
        if (_wirelessDiscoveryEnabled.value) {
            AwaDiscovery.unregister()
            appContext?.let { AwaDiscovery.register(it, 8080, mode.name) }
        }

        if (!wasRunning) return
        if (wasPreviewPinned) {
            localPreviewPinned = true
            _showLocalPreview.value = true
            startPreviewHideTimer()
        }
        if (mode == StreamMode.H264_RTSP) {
            startRtspWakeListener()
            if (localPreviewPinned) scheduleRtspCameraStart()
        } else if (hasActiveClient || localPreviewPinned) {
            startActiveStream()
        }
    }

    private fun startActiveStream() {
        when (_streamMode.value) {
            StreamMode.MJPEG -> {
                _isPreviewActive.value = true
                if (lifecycleOwner != null && previewView != null && mjpegCamera == null) bindCamera()
            }
            StreamMode.H264_RTSP -> startRtspWakeListener()
        }
    }

    private fun stopActiveStream() {
        when (_streamMode.value) {
            StreamMode.MJPEG -> {
                unbindCamera()
                _isPreviewActive.value = false
            }
            StreamMode.H264_RTSP -> {
                stopRtspWakeListener()
                stopRtspCamera()
            }
        }
        hideLocalPreview(restoreRtspWakeListener = false)
    }

    // --- Touch-driven local preview ---

    fun notifyScreenTapped() {
        if (!_isServerRunning.value) return
        localPreviewPinned = true
        _showLocalPreview.value = true
        startPreviewHideTimer()
        when (_streamMode.value) {
            StreamMode.H264_RTSP -> {
                if (rtspCamera == null) scheduleRtspCameraStart()
            }
            StreamMode.MJPEG -> {
                if (mjpegCamera == null && lifecycleOwner != null && previewView != null) {
                    bindCamera()
                }
            }
        }
    }

    private fun startPreviewHideTimer() {
        hidePreviewRunnable?.let { mainHandler.removeCallbacks(it) }
        val runnable = Runnable { hideLocalPreview() }
        hidePreviewRunnable = runnable
        mainHandler.postDelayed(runnable, previewPeekDurationMs)
    }

    private fun hideLocalPreview(restoreRtspWakeListener: Boolean = true) {
        hidePreviewRunnable?.let { mainHandler.removeCallbacks(it) }
        hidePreviewRunnable = null
        localPreviewPinned = false
        _showLocalPreview.value = false
        when (_streamMode.value) {
            StreamMode.H264_RTSP -> {
                if ((rtspCamera?.getStreamClient()?.getNumClients() ?: 0) == 0) {
                    stopRtspCamera()
                    if (restoreRtspWakeListener && _isServerRunning.value) startRtspWakeListener()
                }
            }
            StreamMode.MJPEG -> {
                if (!hasActiveClient && mjpegCamera != null) {
                    unbindCamera()
                    _isPreviewActive.value = false
                }
            }
        }
    }

    private fun buildConnectChecker() = object : ConnectChecker {
        override fun onConnectionStarted(url: String) {
            Log.d("AWA", "RTSP: connection started, url=$url")
        }
        override fun onConnectionSuccess() {
            Log.d("AWA", "RTSP: stream checker reported success")
        }
        override fun onConnectionFailed(reason: String) {
            Log.e("AWA", "RTSP: connection failed - $reason")
        }
        override fun onNewBitrate(bitrate: Long) { }
        override fun onDisconnect() {
            Log.d("AWA", "RTSP: stream checker reported disconnect")
        }
        override fun onAuthError() {
            Log.e("AWA", "RTSP: auth error")
        }
        override fun onAuthSuccess() {
            Log.d("AWA", "RTSP: auth success")
        }
    }

    fun attachPreviewSurface(context: Context, owner: LifecycleOwner, preview: PreviewView) {
        appContext = context.applicationContext
        lifecycleOwner = owner
        previewView = preview
        if (_streamMode.value == StreamMode.MJPEG && _isServerRunning.value && (hasActiveClient || localPreviewPinned)) {
            _isPreviewActive.value = true
            bindCamera()
        }
    }

    fun attachRtspPreviewSurface(view: OpenGlView) {
        Log.d("AWA", "Attach rtsp preview called")
        openGlView = view
        try {
            rtspCamera?.replaceView(view)
            rtspCamera?.startPreview()
        } catch (e: Exception) {
            Log.e("AWA", "RTSP replaceView(view) failed", e)
        }
    }

    fun detachRtspPreviewSurface() {
        val ctx = appContext
        val wasAttached = openGlView != null
        openGlView = null
        if (ctx != null && wasAttached) {
            try {
                if (rtspCamera?.isOnPreview == true) {
                    rtspCamera?.stopPreview()
                }
                rtspCamera?.replaceView(ctx)
            } catch (e: Exception) {
                Log.e("AWA", "RTSP replaceView(context) failed", e)
            }
        }
    }

    private fun startRtspCamera() {
        rtspStartRunnable = null
        if (!_isServerRunning.value || (!rtspWakeRequested && !localPreviewPinned) ||
            _streamMode.value != StreamMode.H264_RTSP
        ) return
        if (rtspCamera != null) return
        stopRtspWakeListener(clearRequested = false)
        val ctx = appContext ?: return
        val s = _settings.value

        val camera = RtspServerCamera2(ctx, buildConnectChecker(), rtspPort)
        rtspCamera = camera
        val activeRtspClients = mutableSetOf<ServerClient>()
        val rtspClientBitrates = ConcurrentHashMap<ServerClient, Long>()
        camera.getStreamClient().setClientListener(object : ClientListener {
            override fun onClientConnected(client: ServerClient) {
                mainHandler.post {
                    if (rtspCamera !== camera) return@post
                    activeRtspClients.add(client)
                    rtspClientBitrates[client] = 0L
                    cancelRtspIdleStop()
                    rtspWakeRequested = false
                    Log.d("AWA", "RTSP: viewer connected; count=${activeRtspClients.size}")
                    _isPreviewActive.value = true
                    if (!localPreviewPinned) _showLocalPreview.value = true
                }
            }

            override fun onClientDisconnected(client: ServerClient) {
                mainHandler.post {
                    if (!activeRtspClients.remove(client) || rtspCamera !== camera) return@post
                    rtspClientBitrates.remove(client)
                    VideoStreamServer.setRtspBandwidthMbps(
                        rtspClientBitrates.values.sum() / 1_000_000f
                    )
                    val noViewersRemain = activeRtspClients.isEmpty()
                    Log.d("AWA", "RTSP: viewer disconnected; count=${activeRtspClients.size}")
                    _isPreviewActive.value = !noViewersRemain
                    if (noViewersRemain && !localPreviewPinned) {
                        _showLocalPreview.value = false
                        scheduleRtspIdleStop(camera, activeRtspClients, RTSP_LAST_VIEWER_GRACE_MS)
                    }
                }
            }

            override fun onClientNewBitrate(bitrate: Long, client: ServerClient) {
                // RootEncoder reports this per-client bitrate in bits per second.
                rtspClientBitrates[client] = bitrate.coerceAtLeast(0L)
                VideoStreamServer.setRtspBandwidthMbps(
                    rtspClientBitrates.values.sum() / 1_000_000f
                )
            }
        })

        val lowLat = _lowLatencyMode.value
        val targetBitrate = if (lowLat) lowLatencyBitrateFor(s.resolution.size) else rtspBitrate
        val iFrameInterval = if (lowLat) 1 else 2
        val videoOk = try {
            if (lowLat) {
                // Force hardware H.264 encoder, 1s GOP, and capped bitrate to avoid
                // Wi-Fi/TCP bufferbloat. Note: avoid raw AVCProfileBaseline (profile 66
                // without constrained flag), which Windows D3D11VA hardware decoders reject.
                camera.forceCodecType(
                    CodecUtil.CodecType.HARDWARE,
                    CodecUtil.CodecType.FIRST_COMPATIBLE_FOUND
                )
                camera.prepareVideo(
                    s.resolution.size.width,
                    s.resolution.size.height,
                    30,
                    targetBitrate,
                    iFrameInterval,
                    0
                )
            } else {
                camera.prepareVideo(s.resolution.size.width, s.resolution.size.height, 30, targetBitrate, 0)
            }
        } catch (e: Exception) {
            Log.e("AWA", "RTSP prepareVideo threw", e)
            false
        }
        Log.d("AWA", "RTSP video config: lowLat=$lowLat bitrate=$targetBitrate gop=${iFrameInterval}s ok=$videoOk")
        val wantAudio = shouldStreamAudio()
        val audioOk = if (wantAudio) {
            try {
                // AAC-LC, 48 kHz, mono, 128 kbps with hardware AEC & noise suppression
                camera.prepareAudio(
                    rtspAudioBitrate,
                    rtspAudioSampleRate,
                    false, // mono
                    true,  // echoCanceler
                    true   // noiseSuppressor
                )
            } catch (e: Exception) {
                Log.e("AWA", "RTSP prepareAudio threw; continuing video-only", e)
                false
            }
        } else {
            false
        }
        rtspAudioPrepared = audioOk
        camera.getStreamClient().setOnlyVideo(!audioOk)
        Log.d("AWA", "RTSP prepareVideo=$videoOk wantAudio=$wantAudio prepareAudio=$audioOk onlyVideo=${!audioOk}")

        if (videoOk) {
            StreamForegroundService.start(ctx, withMicrophone = audioOk)
            if (audioOk) {
                audioFocusController?.stop()
                audioFocusController = AudioFocusController(ctx) { interrupted ->
                    mainHandler.post {
                        _audioInterrupted.value = interrupted
                        applyAudioMuteState()
                    }
                }.also { it.start() }
            }
            val flashAvailable = camera.cameraCharacteristics
                .get(CameraCharacteristics.FLASH_INFO_AVAILABLE) ?: false
            val minExposure = runCatching { camera.minExposure }.getOrDefault(0)
            val maxExposure = runCatching { camera.maxExposure }.getOrDefault(0)
            val currentExposure = _settings.value.exposureIndex.coerceIn(minExposure, maxExposure)
            _settings.value = _settings.value.copy(
                hasFlashUnit = flashAvailable,
                exposureRange = minExposure..maxExposure,
                exposureIndex = currentExposure
            )
            // Refresh the RTSP camera's supported zoom/exposure ranges now.
            // RootEncoder creates its Camera2 capture request asynchronously in
            // startStream(), so applying controls here would be ignored.
            val zoomRange = runCatching { camera.getZoomRange() }.getOrNull()
            val maxZoom = zoomRange?.upper ?: _settings.value.zoomMax
            val minZoom = zoomRange?.lower ?: _settings.value.zoomMin
            val currentZoom = _settings.value.zoom.coerceIn(minZoom, maxZoom)
            _settings.value = _settings.value.copy(zoomMin = minZoom, zoomMax = maxZoom, zoom = currentZoom)

            openGlView?.let { view ->
                try {
                    camera.replaceView(view)
                    camera.startPreview()
                } catch (e: Exception) {
                    Log.e("AWA", "RTSP replaceView during start failed", e)
                }
            }
            try {
                val controlsRestored = AtomicBoolean(false)
                camera.setFpsListener {
                    if (controlsRestored.compareAndSet(false, true)) {
                        mainHandler.post {
                            if (rtspCamera === camera) {
                                restoreRtspCameraControls(camera)
                            }
                        }
                    }
                }
                camera.startStream()
                applyAudioMuteState()
                rtspWakeRequested = false
                Log.d("AWA", "RTSP server started on port $rtspPort (audio=$rtspAudioPrepared)")
                if (!localPreviewPinned) {
                    scheduleRtspIdleStop(camera, activeRtspClients, RTSP_NO_VIEWER_TIMEOUT_MS)
                }
            } catch (e: Exception) {
                Log.e("AWA", "RTSP stream start failed", e)
                if (rtspCamera === camera) rtspCamera = null
                runCatching { camera.stopStream() }
                runCatching { camera.stopCamera() }
                rtspStoppedAtMs = System.currentTimeMillis()
                rtspWakeRequested = false
                startRtspWakeListener()
            }
        } else {
            Log.e("AWA", "RTSP: prepareVideo failed, not starting stream")
            rtspCamera = null
            runCatching { camera.stopStream() }
            runCatching { camera.stopCamera() }
            rtspStoppedAtMs = System.currentTimeMillis()
            rtspWakeRequested = false
            startRtspWakeListener()
        }
    }

    /** Apply saved controls after RootEncoder has produced its first camera frame. */
    private fun restoreRtspCameraControls(camera: RtspServerCamera2) {
        if (rtspCamera !== camera) return

        val settings = _settings.value
        val exposure = settings.exposureIndex.coerceIn(
            camera.minExposure,
            camera.maxExposure
        )
        camera.exposure = exposure

        val zoomRange = runCatching { camera.getZoomRange() }.getOrNull()
        val minZoom = zoomRange?.lower ?: settings.zoomMin
        val maxZoom = zoomRange?.upper ?: settings.zoomMax
        val zoom = settings.zoom.coerceIn(minZoom, maxZoom)
        _settings.value = settings.copy(
            exposureIndex = exposure,
            zoomMin = minZoom,
            zoomMax = maxZoom,
            zoom = zoom
        )
        runCatching { camera.setZoom(zoom) }
            .onFailure { Log.e("AWA", "RTSP zoom restore failed", it) }

        if (settings.focusMode == FocusMode.MANUAL) {
            applyManualFocus(settings.focusDistance)
        } else {
            val restored = runCatching { camera.enableAutoFocus() }
                .getOrElse {
                    Log.e("AWA", "RTSP autofocus restore failed", it)
                    false
                }
            if (!restored) Log.w("AWA", "RTSP autofocus restore was not accepted")
        }
        Log.d(
            "AWA",
            "RTSP controls restored after first frame: exposure=$exposure, zoom=$zoom, focus=${settings.focusMode}"
        )
    }

    private fun startRtspWakeListener() {
        if (!_isServerRunning.value || _streamMode.value != StreamMode.H264_RTSP ||
            rtspCamera != null || rtspWakeRequested || rtspWakeServerSocket != null
        ) return

        val socket = try {
            ServerSocket().apply {
                reuseAddress = true
                bind(InetSocketAddress(rtspPort))
            }
        } catch (e: Exception) {
            Log.w("AWA", "RTSP wake listener bind failed; retrying", e)
            if (rtspWakeRetryRunnable == null) {
                val retry = Runnable {
                    rtspWakeRetryRunnable = null
                    startRtspWakeListener()
                }
                rtspWakeRetryRunnable = retry
                mainHandler.postDelayed(retry, RTSP_CAMERA_RESTART_DELAY_MS)
            }
            return
        }

        rtspWakeServerSocket = socket
        val thread = Thread({
            try {
                socket.accept().use { /* AWC retries after this wake-up connection. */ }
                mainHandler.post {
                    if (rtspWakeServerSocket !== socket) return@post
                    stopRtspWakeListener(clearRequested = false)
                    if (_isServerRunning.value && _streamMode.value == StreamMode.H264_RTSP) {
                        rtspWakeRequested = true
                        Log.d("AWA", "RTSP client detected; starting camera")
                        scheduleRtspCameraStart()
                    }
                }
            } catch (e: SocketException) {
                if (!socket.isClosed) Log.e("AWA", "RTSP wake listener failed", e)
            } catch (e: Exception) {
                Log.e("AWA", "RTSP wake listener failed", e)
                mainHandler.post {
                    if (rtspWakeServerSocket === socket) {
                        stopRtspWakeListener()
                        startRtspWakeListener()
                    }
                }
            }
        }, "AWA-RTSP-Wake").apply {
            isDaemon = true
            start()
        }
        rtspWakeThread = thread
    }

    private fun stopRtspWakeListener(clearRequested: Boolean = true) {
        rtspWakeRetryRunnable?.let { mainHandler.removeCallbacks(it) }
        rtspWakeRetryRunnable = null
        val socket = rtspWakeServerSocket
        rtspWakeServerSocket = null
        rtspWakeThread = null
        runCatching { socket?.close() }
        if (clearRequested) rtspWakeRequested = false
    }

    private fun cancelRtspIdleStop() {
        rtspIdleStopRunnable?.let { mainHandler.removeCallbacks(it) }
        rtspIdleStopRunnable = null
    }

    private fun scheduleRtspIdleStop(
        camera: RtspServerCamera2,
        clients: Set<ServerClient>,
        delayMs: Long
    ) {
        cancelRtspIdleStop()
        val idleStop = Runnable {
            rtspIdleStopRunnable = null
            if (rtspCamera !== camera || clients.isNotEmpty() || localPreviewPinned ||
                !_isServerRunning.value || _streamMode.value != StreamMode.H264_RTSP
            ) return@Runnable

            Log.d("AWA", "No RTSP viewers; releasing camera and waiting for the next connection")
            stopRtspCamera()
            startRtspWakeListener()
        }
        rtspIdleStopRunnable = idleStop
        mainHandler.postDelayed(idleStop, delayMs)
    }

    private fun scheduleRtspCameraStart() {
        if (!_isServerRunning.value || (!rtspWakeRequested && !localPreviewPinned) ||
            _streamMode.value != StreamMode.H264_RTSP
        ) return
        if (rtspCamera != null) return
        rtspStartRunnable?.let { mainHandler.removeCallbacks(it) }
        val start = Runnable {
            rtspStartRunnable = null
            if (_isServerRunning.value && (rtspWakeRequested || localPreviewPinned) &&
                _streamMode.value == StreamMode.H264_RTSP && rtspCamera == null
            ) {
                startRtspCamera()
            }
        }
        rtspStartRunnable = start
        val elapsedSinceStop = System.currentTimeMillis() - rtspStoppedAtMs
        val delayMs = (RTSP_CAMERA_RESTART_DELAY_MS - elapsedSinceStop).coerceAtLeast(0L)
        mainHandler.postDelayed(start, delayMs)
    }

    private fun stopRtspCamera() {
        VideoStreamServer.setRtspBandwidthMbps(null)
        rtspStartRunnable?.let { mainHandler.removeCallbacks(it) }
        rtspStartRunnable = null
        cancelRtspIdleStop()
        audioFocusController?.stop()
        audioFocusController = null
        _audioInterrupted.value = false
        rtspAudioPrepared = false
        val camera = rtspCamera
        rtspCamera = null
        runCatching { camera?.stopStream() }
            .onFailure { Log.e("AWA", "RTSP stream stop failed", it) }
        runCatching { camera?.stopCamera() }
            .onFailure { Log.e("AWA", "RTSP camera stop failed", it) }
        if (camera != null) {
            rtspStoppedAtMs = System.currentTimeMillis()
            appContext?.let { ctx ->
                if (_backgroundStreamingEnabled.value && _isServerRunning.value) {
                    StreamForegroundService.start(ctx, withMicrophone = shouldStreamAudio(), isStreaming = false)
                } else {
                    StreamForegroundService.stop(ctx)
                }
            }
        }
        _isPreviewActive.value = false
    }

    private fun restartRtspCamera(reason: String) {
        if (rtspCamera == null) return
        Log.d("AWA", "Restarting RTSP camera — reason: $reason")

        stopRtspCamera()
        rtspWakeRequested = false
        startRtspWakeListener()
    }

    // --- MJPEG (CameraX) pipeline ---

    private fun bindCamera() {
        val ctx = appContext ?: return
        val owner = lifecycleOwner ?: return
        val preview = previewView ?: return
        // If we just stopped Camera2 (RTSP), wait briefly for HAL camera release
        // before CameraX opens the same camera sensor.
        val sinceRtspStop = System.currentTimeMillis() - rtspStoppedAtMs
        if (rtspStoppedAtMs > 0L && sinceRtspStop < 300L) {
            mainHandler.postDelayed({ bindCamera() }, 300L - sinceRtspStop)
            return
        }
        val generation = ++mjpegBindGeneration
        val s = _settings.value

        val providerFuture = ProcessCameraProvider.getInstance(ctx)
        providerFuture.addListener({
            if (generation != mjpegBindGeneration || !_isServerRunning.value || (!hasActiveClient && !localPreviewPinned) || _streamMode.value != StreamMode.MJPEG) {
                return@addListener
            }
            val provider = providerFuture.get()
            cameraProvider = provider

            val cameraSelector = CameraSelector.Builder()
                .requireLensFacing(s.lensFacing)
                .build()

            val activeRes = s.resolution
            lastReportedSize = null
            _settings.value = _settings.value.copy(activeSize = null)

            // Selector for ImageAnalysis (the stream that is sent to the PC)
            val resSelector = ResolutionSelector.Builder()
                .setAspectRatioStrategy(
                    AspectRatioStrategy(activeRes.aspectRatio, AspectRatioStrategy.FALLBACK_RULE_AUTO)
                )
                .setResolutionStrategy(
                    ResolutionStrategy(activeRes.size, ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER)
                )
                .build()

            // CHANGED: Preview is back to CameraX's default size. Giving it the same 1080p selector
            // as ImageAnalysis (earlier change) made the J6 pipeline much slower and did not fix the stretch.
            val previewUseCase = Preview.Builder()
                .build().also {
                    it.setSurfaceProvider(preview.surfaceProvider)
                }

            val executor = cameraExecutor ?: Executors.newSingleThreadExecutor().also { cameraExecutor = it }

            val imageAnalysis = ImageAnalysis.Builder()
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .setResolutionSelector(resSelector)
                .build()
                .also {
                    it.setAnalyzer(executor) { imageProxy ->
                        val frameStart = System.nanoTime()
                        try {
                            val width = imageProxy.width
                            val height = imageProxy.height
                            val fix = effectiveStretchFix()
                            val nv21 = if (kotlin.math.abs(fix - 1f) > 0.01f) {
                                imageProxyToNv21Corrected(imageProxy, fix)
                            } else {
                                imageProxyToNv21(imageProxy)
                            }

                            if (jpegViewerCount.get() > 0) {
                                try {
                                    val jpegQuality = _settings.value.jpegQuality
                                    val yuvImage = YuvImage(nv21, ImageFormat.NV21, width, height, null)
                                    val out = ByteArrayOutputStream()
                                    yuvImage.compressToJpeg(
                                        Rect(0, 0, width, height),
                                        jpegQuality,
                                        out
                                    )
                                    val jpegBytes = out.toByteArray()
                                    currentFrame = jpegBytes
                                    VideoStreamServer.latestFrame = jpegBytes
                                } catch (e: Exception) {
                                    Log.e("AWA", "JPEG compression failed", e)
                                }
                            }
                        } catch (e: Exception) {
                            Log.e("AWA", "Analyzer callback failed", e)
                        } finally {
                            val fw = imageProxy.width
                            val fh = imageProxy.height
                            imageProxy.close()
                            val nowNs = System.nanoTime()
                            if (lastReportedSize?.let { it.width != fw || it.height != fh } != false) {
                                val real = Size(fw, fh)
                                lastReportedSize = real
                                mainHandler.post { _settings.value = _settings.value.copy(activeSize = real) }
                            }
                            analyzerFrames++
                            analyzerBusyNs += nowNs - frameStart
                            if (nowNs - analyzerWindowStart >= 2_000_000_000L) {
                                val secs = (nowNs - analyzerWindowStart) / 1e9
                                measuredMjpegFps = (analyzerFrames / secs).toFloat()
                                VideoStreamServer.setMobileFps(measuredMjpegFps)
                                Log.d(
                                    "AWA",
                                    "Analyzer in: ${"%.1f".format(analyzerFrames / secs)} fps, " +
                                            "busy ${analyzerBusyNs / analyzerFrames / 1_000_000} ms/frame, size=${fw}x${fh}"
                                )
                                analyzerFrames = 0
                                analyzerBusyNs = 0L
                                analyzerWindowStart = nowNs
                            }
                        }
                    }
                }

            provider.unbindAll()
            val camera = provider.bindToLifecycle(owner, cameraSelector, previewUseCase, imageAnalysis)
            mjpegCamera = camera
            StreamForegroundService.start(ctx, withMicrophone = false)
            Log.d(
                "AWA",
                "Requested ${activeRes.label} | preview=${previewUseCase.resolutionInfo?.resolution} " +
                        "analysis=${imageAnalysis.resolutionInfo?.resolution}"
            )
            val exposureState = camera.cameraInfo.exposureState
            val exposureRange = exposureState.exposureCompensationRange.lower..
                exposureState.exposureCompensationRange.upper
            val settingsToRestore = _settings.value
            val exposureToRestore = settingsToRestore.exposureIndex.coerceIn(
                exposureRange.first,
                exposureRange.last
            )
            _settings.value = settingsToRestore.copy(
                exposureRange = exposureRange,
                exposureIndex = exposureToRestore
            )
            if (exposureToRestore != exposureState.exposureCompensationIndex) {
                camera.cameraControl.setExposureCompensationIndex(exposureToRestore)
            }
            _settings.value = _settings.value.copy(
                hasFlashUnit = camera.cameraInfo.hasFlashUnit()  // add this field to CameraSettings
            )

            // Refresh zoom range for the bound camera and re-apply stored zoom
            val zoomState = camera.cameraInfo.zoomState.value
            val maxZoom = zoomState?.maxZoomRatio ?: _settings.value.zoomMax
            val minZoom = zoomState?.minZoomRatio ?: _settings.value.zoomMin
            val currentZoom = _settings.value.zoom.coerceIn(minZoom, maxZoom)
            _settings.value = _settings.value.copy(zoomMin = minZoom, zoomMax = maxZoom, zoom = currentZoom)
            if (currentZoom != 1f) {
                runCatching { camera.cameraControl.setZoomRatio(currentZoom) }
                    .onFailure { Log.e("AWA", "MJPEG zoom reapply failed", it) }
            }
            if (_settings.value.focusMode == FocusMode.MANUAL) {
                applyManualFocus(_settings.value.focusDistance)
            } else {
                cancelFocusAndMetering()
            }
        }, ContextCompat.getMainExecutor(ctx))
    }

    private fun unbindCamera() {
        mjpegBindGeneration++
        cameraProvider?.unbindAll()
        cameraExecutor?.shutdown()
        cameraExecutor = null
        cameraProvider = null
        currentFrame = null
        mjpegCamera = null
        VideoStreamServer.latestFrame = null
        appContext?.let { StreamForegroundService.stop(it) }
    }

    private fun imageProxyToNv21(image: androidx.camera.core.ImageProxy): ByteArray {
        val width = image.width
        val height = image.height
        val ySize = width * height
        val uvSize = width * height / 2
        val nv21 = ByteArray(ySize + uvSize)

        val yBuffer = image.planes[0].buffer
        val uBuffer = image.planes[1].buffer
        val vBuffer = image.planes[2].buffer

        val yRowStride = image.planes[0].rowStride
        val uvRowStride = image.planes[1].rowStride
        val uvPixelStride = image.planes[1].pixelStride

        var outputOffset = 0
        if (yRowStride == width) {
            yBuffer.get(nv21, 0, ySize)
            outputOffset = ySize
        } else {
            var yOffset = 0
            for (i in 0 until height) {
                yBuffer.position(yOffset)
                yBuffer.get(nv21, outputOffset, width)
                outputOffset += width
                yOffset += yRowStride
            }
        }

        val uvHeight = height / 2
        val uvWidth = width / 2

        for (row in 0 until uvHeight) {
            for (col in 0 until uvWidth) {
                val uvIndex = row * uvRowStride + col * uvPixelStride
                nv21[outputOffset++] = vBuffer.get(uvIndex)
                nv21[outputOffset++] = uBuffer.get(uvIndex)
            }
        }

        return nv21
    }

    /**
     * Same as imageProxyToNv21, but corrects a stretched frame by zooming in on the centre
     * and resampling (nearest neighbour) back to the original size.
     * fix > 1: frame looks too wide  -> crop rows (zoom vertically)
     * fix < 1: frame looks too narrow -> crop columns (zoom horizontally)
     */
    private fun imageProxyToNv21Corrected(image: androidx.camera.core.ImageProxy, fix: Float): ByteArray {
        val width = image.width
        val height = image.height
        val ySize = width * height
        val nv21 = ByteArray(ySize + width * height / 2)

        val yBuffer = image.planes[0].buffer
        val uBuffer = image.planes[1].buffer
        val vBuffer = image.planes[2].buffer
        val yRowStride = image.planes[0].rowStride
        val uvRowStride = image.planes[1].rowStride
        val uvPixelStride = image.planes[1].pixelStride

        val rowZoom = maxOf(1f, fix)
        val colZoom = maxOf(1f, 1f / fix)
        val cropH = height / rowZoom
        val cropTop = (height - cropH) / 2f
        val cropW = width / colZoom
        val cropLeft = (width - cropW) / 2f

        val srcX = IntArray(width) { x ->
            (cropLeft + (x + 0.5f) * cropW / width).toInt().coerceIn(0, width - 1)
        }
        val rowBuf = ByteArray(width)
        var out = 0
        for (y in 0 until height) {
            val srcY = (cropTop + (y + 0.5f) * cropH / height).toInt().coerceIn(0, height - 1)
            yBuffer.position(srcY * yRowStride)
            yBuffer.get(rowBuf, 0, width)
            if (colZoom == 1f) {
                System.arraycopy(rowBuf, 0, nv21, out, width)
                out += width
            } else {
                for (x in 0 until width) nv21[out++] = rowBuf[srcX[x]]
            }
        }

        val uvHeight = height / 2
        val uvWidth = width / 2
        val srcUx = IntArray(uvWidth) { x ->
            ((cropLeft / 2f) + (x + 0.5f) * (cropW / 2f) / uvWidth).toInt().coerceIn(0, uvWidth - 1)
        }
        for (row in 0 until uvHeight) {
            val srcRow = ((cropTop / 2f) + (row + 0.5f) * (cropH / 2f) / uvHeight).toInt().coerceIn(0, uvHeight - 1)
            val rowBase = srcRow * uvRowStride
            for (col in 0 until uvWidth) {
                val idx = rowBase + srcUx[col] * uvPixelStride
                nv21[out++] = vBuffer.get(idx)
                nv21[out++] = uBuffer.get(idx)
            }
        }
        return nv21
    }

    // --- Focus ---

    fun toggleFocusMode() {
        val newMode = if (_settings.value.focusMode == FocusMode.AUTO) FocusMode.MANUAL else FocusMode.AUTO
        _settings.value = _settings.value.copy(focusMode = newMode)
        if (newMode == FocusMode.MANUAL) {
            applyManualFocus(_settings.value.focusDistance)
        } else {
            cancelFocusAndMetering()
        }
    }

    fun setFocusDistance(distance: Float) {
        _settings.value = _settings.value.copy(focusDistance = distance)
        if (_settings.value.focusMode == FocusMode.MANUAL) {
            applyManualFocus(distance)
        }
    }

    @OptIn(ExperimentalCamera2Interop::class)
    private fun applyManualFocus(dist: Float) {
        Log.d("AWA","$dist")
        val distance = 1f - dist
        if (_streamMode.value == StreamMode.MJPEG) {
            val currentCamera = mjpegCamera ?: return
            val camera2Info = Camera2CameraInfo.from(currentCamera.cameraInfo)
            val minFocusDistance = camera2Info.getCameraCharacteristic(
                CameraCharacteristics.LENS_INFO_MINIMUM_FOCUS_DISTANCE
            ) ?: 0f

            if (minFocusDistance == 0f) return

            val focusDiopters = distance * minFocusDistance
            val camera2Control = Camera2CameraControl.from(currentCamera.cameraControl)
            val options = CaptureRequestOptions.Builder()
                .setCaptureRequestOption(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_OFF)
                .setCaptureRequestOption(CaptureRequest.LENS_FOCUS_DISTANCE, focusDiopters)
                .build()

            camera2Control.setCaptureRequestOptions(options)
        } else {
            val currentCamera = rtspCamera ?: return
            val minFocusDistance = currentCamera.cameraCharacteristics.get(
                CameraCharacteristics.LENS_INFO_MINIMUM_FOCUS_DISTANCE
            ) ?: 0f

            if (minFocusDistance == 0f) return

            if (currentCamera.isAutoFocusEnabled) {
                currentCamera.disableAutoFocus()
            }
            Log.d("AWA", "AutoFocus state: ${currentCamera.isAutoFocusEnabled}")
            currentCamera.setFocusDistance(distance * minFocusDistance)
        }
    }

    @OptIn(ExperimentalCamera2Interop::class)
    private fun cancelFocusAndMetering() {
        if (_streamMode.value == StreamMode.MJPEG) {
            val currentCamera = mjpegCamera ?: return
            val camera2Control = Camera2CameraControl.from(currentCamera.cameraControl)
            camera2Control.clearCaptureRequestOptions()
            currentCamera.cameraControl.cancelFocusAndMetering()
        } else {
            var focus = rtspCamera?.isAutoFocusEnabled
            Log.d("AWA", "RTSP cancel manual , Autofocus before : $focus")
            rtspCamera?.enableAutoFocus()
            focus = rtspCamera?.isAutoFocusEnabled
            Log.d("AWA", "RTSP cancel manual , Autofocus after: $focus")
        }
    }

    fun tapToFocus(x: Float, y: Float, width: Float, height: Float) {
        val cameraControl = mjpegCamera?.cameraControl ?: return
        _settings.value = _settings.value.copy(focusMode = FocusMode.AUTO)

        val factory = SurfaceOrientedMeteringPointFactory(width, height)
        val point = factory.createPoint(x, y)
        val action = FocusMeteringAction.Builder(point, FocusMeteringAction.FLAG_AF)
            .setAutoCancelDuration(3, TimeUnit.SECONDS)
            .build()

        cameraControl.startFocusAndMetering(action)
    }

    fun tapToFocus(view: View, event: MotionEvent) {
        _settings.value = _settings.value.copy(focusMode = FocusMode.AUTO)
        rtspCamera?.tapToFocus(view, event)
    }

    fun switchCamera() {
        val newFacing = if (_settings.value.lensFacing == CameraSelector.LENS_FACING_BACK)
            CameraSelector.LENS_FACING_FRONT else CameraSelector.LENS_FACING_BACK
        _settings.value = _settings.value.copy(lensFacing = newFacing)
        refreshResolutions()

        when (_streamMode.value) {
            StreamMode.MJPEG -> bindCamera() // already re-derives hasFlashUnit via its callback
            StreamMode.H264_RTSP -> {
                try {
                    rtspCamera?.switchCamera()
                    val flashAvailable = rtspCamera?.cameraCharacteristics
                        ?.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) ?: false
                    _settings.value = _settings.value.copy(hasFlashUnit = flashAvailable)
                    Log.d("AWA", "RTSP switchCamera successful")
                } catch (e: Exception) {
                    Log.e("AWA", "RTSP switchCamera failed", e)
                }
            }
        }
    }

    fun setCameraFacing(back: Boolean) {
        val target = if (back) CameraSelector.LENS_FACING_BACK else CameraSelector.LENS_FACING_FRONT
        if (_settings.value.lensFacing == target) return
        applyCameraFacing(target)
    }

    private fun applyCameraFacing(facing: Int) {
        _settings.value = _settings.value.copy(lensFacing = facing)
        refreshResolutions()
        when (_streamMode.value) {
            StreamMode.MJPEG -> bindCamera()
            StreamMode.H264_RTSP -> {
                try {
                    rtspCamera?.switchCamera()
                } catch (e: Exception) {
                    Log.e("AWA", "RTSP switchCamera failed", e)
                }
            }
        }
    }

    fun toggleFlash() {
        val targetState = !_settings.value.isFlashEnabled
        _settings.value = _settings.value.copy(isFlashEnabled = targetState)
        applyFlash(targetState)
    }

    fun applyFlash(enable: Boolean) {
        when (_streamMode.value) {
            StreamMode.MJPEG -> {
                mjpegCamera?.let { camera ->
                    if (camera.cameraInfo.hasFlashUnit()) {
                        camera.cameraControl.enableTorch(enable)
                    } else {
                        Log.w("AWA", "MJPEG: Device has no flash unit")
                    }
                }
            }

            StreamMode.H264_RTSP -> {
                rtspCamera?.let { camera ->
                    try {
                        if (enable) {
                            camera.enableLantern()
                        } else {
                            camera.disableLantern()
                        }
                        Log.d("AWA", "RTSP Lantern active: ${camera.isLanternEnabled}")
                    } catch (e: Exception) {
                        Log.e("AWA", "Failed to toggle RTSP lantern", e)
                    }
                }
            }
        }
    }

    fun setResolution(res: StreamResolution) {
        // CHANGED: ignore sizes this camera can't deliver in MJPEG mode
        if (res !in resolutionsForCurrentMode()) {
            Log.w("AWA", "Resolution ${res.label} not supported by this camera, ignoring")
            return
        }
        _settings.value = _settings.value.copy(resolution = res)
        when (_streamMode.value) {
            StreamMode.MJPEG -> {
                if (cameraProvider != null) bindCamera()
            }
            StreamMode.H264_RTSP -> restartRtspCamera("resolution changed to ${res.label}")
        }
    }

    /** Stretch correction actually in effect (only while 1080p is selected). */
    fun effectiveStretchFix(): Float {
        val s = _settings.value
        return if (s.resolution == StreamResolution.P1080) s.stretchFix else 1f
    }

    fun setStretchFix(value: Float) {
        _settings.value = _settings.value.copy(stretchFix = value.coerceIn(0.67f, 1.5f))
    }

    fun setQuality(quality: Int) {
        _settings.value = _settings.value.copy(jpegQuality = quality)
    }

    fun setZoom(zoom: Float) {
        val (minZoom, maxZoom) = getZoomRange()
        val clamped = zoom.coerceIn(minZoom, maxZoom)
        if (_settings.value.zoom == clamped) return
        _settings.value = _settings.value.copy(zoom = clamped)
        applyZoom(clamped)
    }

    fun pinchZoom(zoomChange: Float) {
        if (zoomChange <= 0f || zoomChange.isNaN()) return
        setZoom(_settings.value.zoom * zoomChange)
    }

    fun getMaxZoom(): Float {
        val live = when (_streamMode.value) {
            StreamMode.MJPEG -> mjpegCamera?.cameraInfo?.zoomState?.value?.maxZoomRatio
            StreamMode.H264_RTSP -> runCatching { rtspCamera?.getZoomRange()?.upper }.getOrNull()
        }
        val resolved = live ?: _settings.value.zoomMax
        return if (resolved > 1f) resolved else _settings.value.zoomMax
    }

    fun getMinZoom(): Float {
        val live = when (_streamMode.value) {
            StreamMode.MJPEG -> mjpegCamera?.cameraInfo?.zoomState?.value?.minZoomRatio
            StreamMode.H264_RTSP -> runCatching { rtspCamera?.getZoomRange()?.lower }.getOrNull()
        }
        val resolved = live ?: _settings.value.zoomMin
        return if (resolved <= 1f) resolved else 1f
    }

    fun getZoomRange(): Pair<Float, Float> {
        val min = getMinZoom()
        val max = getMaxZoom()
        return min to maxOf(max, min)
    }

    private fun applyZoom(zoom: Float) {
        when (_streamMode.value) {
            StreamMode.MJPEG -> runCatching {
                mjpegCamera?.cameraControl?.setZoomRatio(zoom)
            }.onFailure { Log.e("AWA", "MJPEG setZoomRatio failed", it) }
            StreamMode.H264_RTSP -> runCatching {
                rtspCamera?.setZoom(zoom)
            }.onFailure { Log.e("AWA", "RTSP setZoom failed", it) }
        }
    }

    fun setExposure(index: Int) {
        val range = _settings.value.exposureRange
        val clampedIndex = index.coerceIn(range.first, range.last)
        if (_streamMode.value == StreamMode.MJPEG) {
            mjpegCamera?.cameraControl?.setExposureCompensationIndex(clampedIndex)
        } else {
            rtspCamera?.exposure = clampedIndex
        }
        _settings.value = _settings.value.copy(exposureIndex = clampedIndex)
    }

    override fun onCleared() {
        stopRtspWakeListener()
        hideLocalPreview(restoreRtspWakeListener = false)
        unbindCamera()
        stopRtspCamera()
        AwaDiscovery.unregister()
    }
}
