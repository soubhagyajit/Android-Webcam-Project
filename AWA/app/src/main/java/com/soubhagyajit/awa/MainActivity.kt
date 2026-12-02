package com.soubhagyajit.awa

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.util.Log
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.HelpOutline
import androidx.compose.material.icons.filled.BatteryChargingFull
import androidx.compose.material.icons.filled.Cameraswitch
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.DarkMode
import androidx.compose.material.icons.filled.FlashOff
import androidx.compose.material.icons.filled.FlashOn
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.MicOff
import androidx.compose.material.icons.filled.PowerSettingsNew
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Videocam
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Popup
import androidx.camera.core.CameraSelector
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.viewmodel.compose.viewModel
import com.soubhagyajit.awa.ui.components.Preview
import com.soubhagyajit.awa.ui.theme.AWATheme
import com.soubhagyajit.awa.viewModel.CameraViewModel
import java.net.Inet4Address
import java.net.NetworkInterface

private val HudSurface = Color(0xCC0B1120)
private val HudBorder = Color(0x3394A3B8)
private val DrawerSurface = Color(0xF20B1120)
private val AccentEmerald = Color(0xFF10B981)
private val AccentCyan = Color(0xFF38BDF8)
private val AccentAmber = Color(0xFFF59E0B)
private val AccentRed = Color(0xFFEF4444)
private val TextPrimary = Color(0xFFF8FAFC)
private val TextMuted = Color(0xFF94A3B8)

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Keep screen on when in foreground (user can still lock/turn screen off
        // and RTSP streaming continues in StreamForegroundService).
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
        WindowCompat.setDecorFitsSystemWindows(window, false)
        enableEdgeToEdge()
        hideStatusBar()
        setContent {
            AWATheme {
                Scaffold(
                    modifier = Modifier.fillMaxSize(),
                    containerColor = Color.Black
                ) { _ ->
                    CameraScreen()
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        hideStatusBar()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            window.decorView.post { hideStatusBar() }
        }
    }

    private fun hideStatusBar() {
        WindowInsetsControllerCompat(window, window.decorView).apply {
            hide(WindowInsetsCompat.Type.statusBars())
            systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        }
    }
}

@Composable
fun CameraScreen(camView: CameraViewModel = viewModel()) {
    val hasPermission by checkPermissions(*requiredPermissions())
    if (hasPermission) {
        CameraContent(camView)
    } else {
        Box(
            Modifier
                .fillMaxSize()
                .background(Color(0xFF020617)),
            contentAlignment = Alignment.Center
        ) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Icon(
                    Icons.Default.Videocam,
                    contentDescription = null,
                    tint = AccentCyan,
                    modifier = Modifier.size(48.dp)
                )
                Spacer(Modifier.height(12.dp))
                Text(
                    "Camera permission is required to stream.",
                    color = TextPrimary,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.Medium
                )
            }
        }
    }
}

fun requiredPermissions(): Array<String> = buildList {
    add(Manifest.permission.CAMERA)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        add(Manifest.permission.POST_NOTIFICATIONS)
    }
    if (Build.VERSION.SDK_INT >= 37) {
        add(Manifest.permission.ACCESS_LOCAL_NETWORK)
    }
}.toTypedArray()

@Composable
private fun HudChip(
    label: String,
    active: Boolean = false,
    accent: Color = AccentCyan,
    onClick: () -> Unit
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(18.dp),
        color = if (active) accent.copy(alpha = 0.22f) else Color.Transparent,
        border = BorderStroke(1.dp, if (active) accent.copy(alpha = 0.7f) else Color.Transparent)
    ) {
        Text(
            text = label,
            color = if (active) accent else TextPrimary,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp)
        )
    }
}

@Composable
private fun HudIconChip(
    icon: ImageVector,
    contentDescription: String,
    active: Boolean = false,
    accent: Color = AccentCyan,
    enabled: Boolean = true,
    onClick: () -> Unit
) {
    Surface(
        onClick = { if (enabled) onClick() },
        shape = CircleShape,
        color = if (active) accent.copy(alpha = 0.22f) else Color.Transparent,
        border = BorderStroke(1.dp, if (active) accent.copy(alpha = 0.7f) else Color.Transparent),
        modifier = Modifier
            .size(36.dp)
            .alpha(if (enabled) 1f else 0.4f)
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = icon,
                contentDescription = contentDescription,
                tint = if (active) accent else TextPrimary,
                modifier = Modifier.size(19.dp)
            )
        }
    }
}

@Composable
private fun CameraContent(camView: CameraViewModel) {
    val isServerRunning by camView.isServerRunning
    val isPreviewActive by camView.isPreviewActive
    val showLocalPreview by camView.showLocalPreview

    var isSettingsOpen by remember { mutableStateOf(false) }

    val context = LocalContext.current

    val streamMode by camView.streamMode
    val audioEnabled by camView.audioEnabled
    val audioMuted by camView.audioMuted
    val lowLatencyMode by camView.lowLatencyMode
    var showExposureSlider by remember { mutableStateOf(false) }

    val settings by camView.settings
    val exposureIndex = settings.exposureIndex
    val exposureRange = settings.exposureRange
    val focusMode = settings.focusMode
    val focusDistance = settings.focusDistance
    var showFocusSlider by remember { mutableStateOf(false) }
    var showZoomSlider by remember { mutableStateOf(false) }
    val ipAddress by remember { mutableStateOf(getLocalIpAddress() ?: "USB / Local") }

    // Burn-in-safe dim screen overlay
    var isScreenBlanked by remember { mutableStateOf(false) }

    LaunchedEffect(isScreenBlanked) {
        (context as? Activity)?.window?.let { win ->
            win.attributes = win.attributes.apply {
                screenBrightness = if (isScreenBlanked) {
                    0.0f
                } else {
                    WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
                }
            }
        }
    }

    LaunchedEffect(Unit) {
        camView.initialize(context)
    }

    val isRtsp = streamMode == CameraViewModel.StreamMode.H264_RTSP
    val port = if (isRtsp) 8554 else 8080

    Box(modifier = Modifier.fillMaxSize().background(Color.Black)) {

        // Camera Preview surface
        Box(
            modifier = Modifier
                .fillMaxSize()
                .pointerInput(Unit) {
                    detectTapGestures { offset ->
                        showExposureSlider = false
                        showZoomSlider = false
                        showFocusSlider = false
                        camView.notifyScreenTapped()
                        camView.tapToFocus(
                            x = offset.x,
                            y = offset.y,
                            width = size.width.toFloat(),
                            height = size.height.toFloat()
                        )
                    }
                }
                .pointerInput(Unit) {
                    detectTransformGestures { _, _, zoomChange, _ ->
                        camView.pinchZoom(zoomChange)
                    }
                }
        ) {
            Preview(
                camView,
                Modifier
                    .fillMaxSize()
                    .alpha(if (showLocalPreview) 1f else 0f)
            )

            if (!showLocalPreview) {
                Box(
                    Modifier
                        .fillMaxSize()
                        .background(Color(0xFF020617)),
                    contentAlignment = Alignment.Center
                ) {
                    Surface(
                        shape = RoundedCornerShape(20.dp),
                        color = HudSurface,
                        border = BorderStroke(1.dp, HudBorder)
                    ) {
                        Column(
                            modifier = Modifier.padding(horizontal = 28.dp, vertical = 20.dp),
                            horizontalAlignment = Alignment.CenterHorizontally
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp)
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(10.dp)
                                        .clip(CircleShape)
                                        .background(
                                            when {
                                                !isServerRunning -> AccentRed
                                                isPreviewActive -> AccentEmerald
                                                else -> AccentAmber
                                            }
                                        )
                                )
                                Text(
                                    text = when {
                                        !isServerRunning -> "Server Stopped"
                                        isPreviewActive -> "Streaming Live"
                                        else -> "Ready · Waiting for AWC"
                                    },
                                    color = TextPrimary,
                                    fontSize = 18.sp,
                                    fontWeight = FontWeight.SemiBold
                                )
                            }
                            Spacer(Modifier.height(6.dp))
                            Text(
                                text = "$ipAddress:$port  ·  ${if (isRtsp) "RTSP H.264" else "MJPEG"}  ·  ${settings.resolution.key}",
                                color = AccentCyan,
                                fontSize = 13.sp,
                                fontFamily = FontFamily.Monospace
                            )
                            Spacer(Modifier.height(8.dp))
                            Text(
                                text = if (isRtsp)
                                    "Tap anywhere to preview · Safe to turn screen off while streaming"
                                else
                                    "Tap anywhere to preview · Switch to RTSP for audio & screen-off",
                                color = TextMuted,
                                fontSize = 12.sp
                            )
                        }
                    }
                }
            }
        }

        // Top Pro-Camera HUD Bar
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .align(Alignment.TopCenter)
                .navigationBarsPadding()
                .displayCutoutPadding()
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            // Left Controls Pill
            Surface(
                shape = RoundedCornerShape(24.dp),
                color = HudSurface,
                border = BorderStroke(1.dp, HudBorder)
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    // Exposure
                    Box {
                        HudChip(
                            label = "EXP ${if (exposureIndex > 0) "+$exposureIndex" else exposureIndex}",
                            active = showExposureSlider || exposureIndex != 0,
                            onClick = {
                                showExposureSlider = !showExposureSlider
                                showZoomSlider = false
                                showFocusSlider = false
                            }
                        )
                        if (showExposureSlider) {
                            Popup(
                                alignment = Alignment.TopStart,
                                offset = IntOffset(0, 128),
                                onDismissRequest = { showExposureSlider = false }
                            ) {
                                Surface(
                                    shape = RoundedCornerShape(14.dp),
                                    color = DrawerSurface,
                                    border = BorderStroke(1.dp, HudBorder)
                                ) {
                                    Column(
                                        modifier = Modifier.padding(14.dp),
                                        horizontalAlignment = Alignment.CenterHorizontally
                                    ) {
                                        Text(
                                            "Exposure ($exposureIndex)",
                                            color = TextPrimary,
                                            fontSize = 12.sp,
                                            fontWeight = FontWeight.Medium
                                        )
                                        Slider(
                                            value = exposureIndex.toFloat(),
                                            onValueChange = { camView.setExposure(it.toInt()) },
                                            valueRange = exposureRange.first.toFloat()..maxOf(
                                                exposureRange.last.toFloat(),
                                                exposureRange.first.toFloat() + 1f
                                            ),
                                            modifier = Modifier.width(300.dp)
                                        )
                                    }
                                }
                            }
                        }
                    }

                    // Zoom
                    Box {
                        HudChip(
                            label = "${"%.1f".format(settings.zoom)}x",
                            active = showZoomSlider || settings.zoom > 1.05f,
                            onClick = {
                                showZoomSlider = !showZoomSlider
                                showExposureSlider = false
                                showFocusSlider = false
                            }
                        )
                        if (showZoomSlider) {
                            Popup(
                                alignment = Alignment.TopStart,
                                offset = IntOffset(0, 128),
                                onDismissRequest = { showZoomSlider = false }
                            ) {
                                Surface(
                                    shape = RoundedCornerShape(14.dp),
                                    color = DrawerSurface,
                                    border = BorderStroke(1.dp, HudBorder)
                                ) {
                                    Column(
                                        modifier = Modifier.padding(14.dp),
                                        horizontalAlignment = Alignment.CenterHorizontally
                                    ) {
                                        Text(
                                            "Zoom ${"%.1f".format(settings.zoom)}x",
                                            color = TextPrimary,
                                            fontSize = 12.sp,
                                            fontWeight = FontWeight.Medium
                                        )
                                        Slider(
                                            value = settings.zoom,
                                            onValueChange = { camView.setZoom(it) },
                                            valueRange = settings.zoomMin..maxOf(
                                                settings.zoomMax,
                                                settings.zoomMin + 0.1f
                                            ),
                                            modifier = Modifier.width(300.dp)
                                        )
                                    }
                                }
                            }
                        }
                    }

                    // Focus Mode
                    Box {
                        HudChip(
                            label = if (focusMode == CameraViewModel.FocusMode.AUTO) "AF" else "MF",
                            active = focusMode == CameraViewModel.FocusMode.MANUAL,
                            accent = AccentAmber,
                            onClick = {
                                camView.toggleFocusMode()
                                showFocusSlider = (camView.settings.value.focusMode == CameraViewModel.FocusMode.MANUAL)
                                showExposureSlider = false
                                showZoomSlider = false
                            }
                        )
                        if (focusMode == CameraViewModel.FocusMode.MANUAL && showFocusSlider) {
                            Popup(
                                alignment = Alignment.TopStart,
                                offset = IntOffset(0, 128),
                                onDismissRequest = { showFocusSlider = false }
                            ) {
                                Surface(
                                    shape = RoundedCornerShape(14.dp),
                                    color = DrawerSurface,
                                    border = BorderStroke(1.dp, HudBorder)
                                ) {
                                    Column(
                                        modifier = Modifier.padding(14.dp),
                                        horizontalAlignment = Alignment.CenterHorizontally
                                    ) {
                                        Text(
                                            "Manual Focus Distance",
                                            color = TextPrimary,
                                            fontSize = 12.sp,
                                            fontWeight = FontWeight.Medium
                                        )
                                        Slider(
                                            value = focusDistance,
                                            onValueChange = { camView.setFocusDistance(it) },
                                            valueRange = 0f..1f,
                                            modifier = Modifier.width(300.dp)
                                        )
                                    }
                                }
                            }
                        }
                    }

                    // Flash
                    HudIconChip(
                        icon = if (settings.isFlashEnabled) Icons.Default.FlashOn else Icons.Default.FlashOff,
                        contentDescription = "Flash",
                        active = settings.isFlashEnabled,
                        accent = AccentAmber,
                        onClick = { camView.toggleFlash() }
                    )

                    // Mic Mute / Unmute
                    if (audioEnabled) {
                        HudIconChip(
                            icon = if (audioMuted || !isRtsp) Icons.Default.MicOff else Icons.Default.Mic,
                            contentDescription = if (audioMuted) "Unmute Microphone" else "Mute Microphone",
                            active = audioMuted || isRtsp,
                            accent = if (audioMuted) AccentRed else AccentEmerald,
                            enabled = isRtsp,
                            onClick = { camView.toggleAudioMuted() }
                        )
                    }

                    // Burn-in-safe DIM screen
                    HudIconChip(
                        icon = Icons.Default.DarkMode,
                        contentDescription = "Dim Screen",
                        onClick = { isScreenBlanked = true }
                    )
                }
            }

            // Right Status Pill
            Surface(
                shape = RoundedCornerShape(24.dp),
                color = HudSurface,
                border = BorderStroke(1.dp, HudBorder)
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Box(
                        modifier = Modifier
                            .size(9.dp)
                            .clip(CircleShape)
                            .background(
                                when {
                                    !isServerRunning -> AccentRed
                                    isPreviewActive -> AccentEmerald
                                    else -> AccentAmber
                                }
                            )
                    )
                    Text(
                        text = if (isRtsp) "RTSP" else "MJPEG",
                        color = AccentCyan,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold
                    )
                    if (isRtsp && lowLatencyMode) {
                        Text(
                            text = "LL",
                            color = AccentEmerald,
                            fontSize = 10.sp,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier
                                .background(AccentEmerald.copy(alpha = 0.16f), RoundedCornerShape(6.dp))
                                .padding(horizontal = 5.dp, vertical = 1.dp)
                        )
                    }
                    if (isServerRunning) {
                        Text(
                            text = "$ipAddress:$port",
                            color = TextPrimary,
                            fontSize = 12.sp,
                            fontFamily = FontFamily.Monospace
                        )
                    } else {
                        Text(
                            text = "Stopped",
                            color = AccentRed,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold
                        )
                    }
                }
            }
        }

        // Bottom Controls Dock
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .align(Alignment.BottomCenter)
                .navigationBarsPadding()
                .displayCutoutPadding()
                .padding(horizontal = 20.dp, vertical = 18.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            // Left: Settings button
            Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                Surface(
                    onClick = { isSettingsOpen = true },
                    shape = RoundedCornerShape(22.dp),
                    color = HudSurface,
                    border = BorderStroke(1.dp, HudBorder)
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Icon(
                            Icons.Default.Settings,
                            contentDescription = "Settings",
                            tint = TextPrimary,
                            modifier = Modifier.size(18.dp)
                        )
                        Text("Settings", color = TextPrimary, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                    }
                }
            }

            // Center: Start / Stop Shutter
            val powerColor = if (isServerRunning) AccentEmerald else AccentRed
            Box(
                modifier = Modifier
                    .size(64.dp)
                    .clip(CircleShape)
                    .background(HudSurface)
                    .border(2.5.dp, powerColor, CircleShape)
                    .clickable { camView.toggleServer() },
                contentAlignment = Alignment.Center
            ) {
                Icon(
                    imageVector = Icons.Default.PowerSettingsNew,
                    contentDescription = if (isServerRunning) "Stop Streaming" else "Start Streaming",
                    tint = powerColor,
                    modifier = Modifier.size(30.dp)
                )
            }

            // Right: Switch Camera
            Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.CenterEnd) {
                val facingLabel = if (settings.lensFacing == CameraSelector.LENS_FACING_BACK) "Back" else "Front"
                Surface(
                    onClick = { camView.switchCamera() },
                    shape = RoundedCornerShape(22.dp),
                    color = HudSurface,
                    border = BorderStroke(1.dp, HudBorder)
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Icon(
                            Icons.Default.Cameraswitch,
                            contentDescription = "Switch Camera",
                            tint = TextPrimary,
                            modifier = Modifier.size(18.dp)
                        )
                        Text(facingLabel, color = TextPrimary, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                    }
                }
            }
        }

        // Burn-in-safe blank screen: opaque black, tap anywhere to restore
        if (isScreenBlanked) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black)
                    .pointerInput(Unit) {
                        detectTapGestures { isScreenBlanked = false }
                    },
                contentAlignment = Alignment.BottomCenter
            ) {
                Text(
                    "Tap anywhere to wake screen",
                    color = Color(0xFF334155),
                    fontSize = 11.sp,
                    modifier = Modifier.padding(bottom = 16.dp)
                )
            }
        }
    }

    SettingsPanel(
        isOpen = isSettingsOpen,
        onClose = { isSettingsOpen = false },
        camView = camView,
        modifier = Modifier.fillMaxSize(),
        settings = settings
    )
}

@Preview(name = "Idle", showBackground = true, uiMode = Configuration.ORIENTATION_LANDSCAPE)
@Composable
fun CameraScreenPreview() {
    CameraScreen()
}

@Composable
private fun SettingsSectionHeader(title: String) {
    Text(
        text = title,
        color = AccentCyan,
        fontSize = 11.sp,
        fontWeight = FontWeight.Bold,
        letterSpacing = 1.sp,
        modifier = Modifier.padding(top = 12.dp, bottom = 6.dp)
    )
}

@Composable
private fun SettingsToggleRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    subtitleColor: Color = TextMuted,
    onCheckedChange: (Boolean) -> Unit
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, color = TextPrimary, fontSize = 14.sp, fontWeight = FontWeight.Medium)
            Text(subtitle, color = subtitleColor, fontSize = 11.sp, lineHeight = 15.sp)
        }
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Color.White,
                checkedTrackColor = AccentEmerald
            )
        )
    }
}

@SuppressLint("BatteryLife")
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsPanel(
    isOpen: Boolean,
    onClose: () -> Unit,
    camView: CameraViewModel,
    modifier: Modifier = Modifier,
    settings: CameraViewModel.CameraSettings
) {
    val configuration = LocalConfiguration.current
    val isLandscape = configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
    val quality = settings.jpegQuality
    var sliderPosition by remember { mutableFloatStateOf(quality.toFloat()) }
    val streamMode by camView.streamMode
    val discoveryEnabled by camView.wirelessDiscoveryEnabled
    val statisticsEnabled by camView.statisticsEnabled
    val lowLatencyMode by camView.lowLatencyMode
    val backgroundStreaming by camView.backgroundStreamingEnabled
    val audioEnabled by camView.audioEnabled
    val hasAudioPermission by camView.hasAudioPermission
    var micPermissionDenied by remember { mutableStateOf(false) }
    val scrollState = rememberScrollState()
    val context = LocalContext.current
    val micPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        micPermissionDenied = !granted
        camView.refreshAudioPermission(enableIfGranted = granted)
    }
    val pm = remember(context) { context.getSystemService(Context.POWER_SERVICE) as PowerManager }
    var batteryUnrestricted by remember(isOpen) {
        mutableStateOf(pm.isIgnoringBatteryOptimizations(context.packageName))
    }

    AnimatedVisibility(
        visible = isOpen,
        enter = slideInHorizontally(initialOffsetX = { it }),
        exit = slideOutHorizontally(targetOffsetX = { it }),
        modifier = modifier
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            // Scrim to close drawer on outside tap
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color(0x66000000))
                    .clickable(onClick = onClose)
            )
            Box(
                modifier = Modifier
                    .fillMaxHeight()
                    .then(if (isLandscape) Modifier.fillMaxWidth(0.48f) else Modifier.fillMaxWidth())
                    .align(Alignment.CenterEnd)
                    .background(DrawerSurface)
                    .border(BorderStroke(1.dp, HudBorder))
                    .systemBarsPadding()
                    .padding(horizontal = 20.dp, vertical = 16.dp)
            ) {
                Column(modifier = Modifier.fillMaxSize()) {
                    // Header
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            "Camera Settings",
                            color = TextPrimary,
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Bold
                        )
                        IconButton(onClick = onClose) {
                            Icon(Icons.Default.Close, contentDescription = "Close", tint = TextPrimary)
                        }
                    }

                    HorizontalDivider(color = HudBorder)

                    Column(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxWidth()
                            .verticalScroll(scrollState)
                            .padding(vertical = 8.dp)
                    ) {
                        SettingsSectionHeader("STREAM")
                        StreamTypeSelector(camView = camView)
                        Spacer(modifier = Modifier.height(10.dp))
                        ResolutionDropdown(camView = camView, settings = settings)

                        if (streamMode == CameraViewModel.StreamMode.MJPEG) {
                            Spacer(modifier = Modifier.height(12.dp))
                            Text("JPEG Quality: ${sliderPosition.toInt()}%", color = TextPrimary, fontSize = 13.sp)
                            Slider(
                                modifier = Modifier.fillMaxWidth(),
                                value = sliderPosition,
                                onValueChange = { sliderPosition = it },
                                onValueChangeFinished = { camView.setQuality(sliderPosition.toInt()) },
                                valueRange = 10f..100f,
                                track = { state ->
                                    SliderDefaults.Track(
                                        sliderState = state,
                                        modifier = Modifier.height(6.dp)
                                    )
                                }
                            )
                        }

                        SettingsSectionHeader("AUDIO")
                        val audioSubtitle = when {
                            streamMode == CameraViewModel.StreamMode.MJPEG ->
                                "MJPEG mode has no audio. Switch to H.264 (RTSP) for mic audio."
                            micPermissionDenied && !hasAudioPermission ->
                                "Microphone permission denied — video-only mode active."
                            else ->
                                "48 kHz mono AAC-LC (128 kbps) with echo cancellation & noise suppression"
                        }
                        SettingsToggleRow(
                            title = "Enable microphone audio",
                            subtitle = audioSubtitle,
                            checked = audioEnabled,
                            subtitleColor = if (streamMode == CameraViewModel.StreamMode.MJPEG || (micPermissionDenied && !hasAudioPermission))
                                AccentAmber else TextMuted,
                            onCheckedChange = { enable ->
                                if (enable && !hasAudioPermission) {
                                    micPermissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
                                } else {
                                    micPermissionDenied = false
                                    camView.setAudioEnabled(enable)
                                }
                            }
                        )

                        SettingsSectionHeader("PERFORMANCE & BACKGROUND")
                        SettingsToggleRow(
                            title = "Low latency mode",
                            subtitle = "1s keyframe, 0 B-frames, capped bitrate for lowest delay",
                            checked = lowLatencyMode,
                            onCheckedChange = camView::setLowLatencyMode
                        )
                        SettingsToggleRow(
                            title = "Background & screen-off streaming",
                            subtitle = "Hold WakeLock + WifiLock so RTSP keeps streaming when screen is off",
                            checked = backgroundStreaming,
                            onCheckedChange = camView::setBackgroundStreamingEnabled
                        )

                        if (!batteryUnrestricted) {
                            OutlinedButton(
                                onClick = {
                                    runCatching {
                                        val intent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                                            data = Uri.parse("package:${context.packageName}")
                                        }
                                        context.startActivity(intent)
                                    }
                                    batteryUnrestricted = pm.isIgnoringBatteryOptimizations(context.packageName)
                                },
                                border = BorderStroke(1.dp, AccentAmber.copy(alpha = 0.6f)),
                                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(vertical = 4.dp)
                            ) {
                                Icon(
                                    Icons.Default.BatteryChargingFull,
                                    contentDescription = null,
                                    tint = AccentAmber,
                                    modifier = Modifier.size(16.dp)
                                )
                                Spacer(Modifier.width(6.dp))
                                Text(
                                    "Allow Unrestricted Battery (for screen-off)",
                                    color = AccentAmber,
                                    fontSize = 12.sp
                                )
                            }
                        }

                        SettingsSectionHeader("SYSTEM")
                        SettingsToggleRow(
                            title = "Enable Statistics",
                            subtitle = "Share phone CPU, battery & FPS stats with AWC",
                            checked = statisticsEnabled,
                            onCheckedChange = camView::setStatisticsEnabled
                        )
                        SettingsToggleRow(
                            title = "Wireless discovery",
                            subtitle = "Advertise this camera via mDNS on local Wi-Fi",
                            checked = discoveryEnabled,
                            onCheckedChange = camView::setWirelessDiscoveryEnabled
                        )
                    }

                    HorizontalDivider(color = HudBorder)
                    TextButton(
                        onClick = { context.startActivity(Intent(context, HelpActivity::class.java)) },
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Icon(Icons.AutoMirrored.Filled.HelpOutline, contentDescription = null, tint = AccentCyan)
                        Spacer(modifier = Modifier.width(8.dp))
                        Text("API Help & Info", color = AccentCyan)
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StreamTypeSelector(camView: CameraViewModel) {
    val streamMode by camView.streamMode
    var expanded by remember { mutableStateOf(false) }

    ExposedDropdownMenuBox(
        expanded = expanded,
        onExpandedChange = { expanded = it }
    ) {
        OutlinedTextField(
            value = streamMode.label,
            onValueChange = {},
            readOnly = true,
            label = { Text("Stream Type", color = TextMuted) },
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(expanded = expanded) },
            colors = OutlinedTextFieldDefaults.colors(
                focusedTextColor = TextPrimary,
                unfocusedTextColor = TextPrimary,
                focusedBorderColor = AccentCyan,
                unfocusedBorderColor = HudBorder
            ),
            modifier = Modifier
                .menuAnchor()
                .fillMaxWidth()
        )

        ExposedDropdownMenu(
            expanded = expanded,
            onDismissRequest = { expanded = false }
        ) {
            CameraViewModel.StreamMode.entries.forEach { mode ->
                DropdownMenuItem(
                    text = { Text(mode.label) },
                    onClick = {
                        camView.setStreamMode(mode)
                        Log.d("AWA", "Stream mode set to ${mode.label}")
                        expanded = false
                    }
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ResolutionDropdown(camView: CameraViewModel, settings: CameraViewModel.CameraSettings) {
    val currentResolution = settings.resolution
    var expanded by remember { mutableStateOf(false) }

    ExposedDropdownMenuBox(
        expanded = expanded,
        onExpandedChange = { expanded = it }
    ) {
        OutlinedTextField(
            value = currentResolution.label,
            onValueChange = {},
            readOnly = true,
            label = { Text("Resolution", color = TextMuted) },
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(expanded = expanded) },
            colors = OutlinedTextFieldDefaults.colors(
                focusedTextColor = TextPrimary,
                unfocusedTextColor = TextPrimary,
                focusedBorderColor = AccentCyan,
                unfocusedBorderColor = HudBorder
            ),
            modifier = Modifier
                .menuAnchor()
                .fillMaxWidth()
        )

        ExposedDropdownMenu(
            expanded = expanded,
            onDismissRequest = { expanded = false }
        ) {
            settings.supportedResolutions.forEach { res ->
                DropdownMenuItem(
                    text = { Text(res.label) },
                    onClick = {
                        camView.setResolution(res)
                        Log.d("AWA", "Resolution set to ${res.label}:${res.size}")
                        expanded = false
                    }
                )
            }
        }
    }
}

fun getLocalIpAddress(): String? {
    try {
        val interfaces = NetworkInterface.getNetworkInterfaces()
        for (networkInterface in interfaces) {
            if (!networkInterface.isUp || networkInterface.isLoopback) continue
            for (address in networkInterface.inetAddresses) {
                if (address is Inet4Address && !address.isLoopbackAddress) {
                    return address.hostAddress
                }
            }
        }
    } catch (e: Exception) {
        Log.e("AWA", "Failed to get IP", e)
    }
    return null
}

@Composable
fun checkPermissions(vararg permissions: String): State<Boolean> {
    val context = LocalContext.current
    if (LocalInspectionMode.current) return remember { mutableStateOf(true) }

    val permissionList = permissions.toList()

    fun isAllGranted() = permissionList.all {
        ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED
    }

    val hasPermissions = remember(permissionList) { mutableStateOf(isAllGranted()) }

    val launcher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) { hasPermissions.value = isAllGranted() }

    LaunchedEffect(permissionList) {
        if (!hasPermissions.value) launcher.launch(permissionList.toTypedArray())
    }

    return hasPermissions
}
