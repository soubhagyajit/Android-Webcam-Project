 <div align="center">

# Android Webcam Project

### Turn your Android phone into a high-quality webcam.

A free, open-source webcam solution featuring high-resolution video streaming, USB and Wi-Fi connectivity, and a virtual webcam for your desktop.

<br>

[![AWA Release](https://img.shields.io/github/v/tag/soubhagyajit/Android-Webcam-Project?filter=a-*&label=AWA&style=for-the-badge)](https://github.com/soubhagyajit/Android-Webcam-Project/releases)
[![AWA Downloads](https://img.shields.io/github/downloads/soubhagyajit/Android-Webcam-Project/a-v1.0.4/total?label=Latest%20Downloads&style=for-the-badge)](https://github.com/soubhagyajit/Android-Webcam-Project/releases)

[![AWC Release](https://img.shields.io/github/v/tag/soubhagyajit/Android-Webcam-Project?filter=c-*&label=AWC&style=for-the-badge)](https://github.com/soubhagyajit/Android-Webcam-Project/releases)
[![AWC Downloads](https://img.shields.io/github/downloads/soubhagyajit/Android-Webcam-Project/c-v1.0.7/total?label=Latest%20Downloads&style=for-the-badge)](https://github.com/soubhagyajit/Android-Webcam-Project/releases)

<br>

![Android](https://img.shields.io/badge/Android-AWA-3DDC84?logo=android&logoColor=white)
![Windows](https://img.shields.io/badge/Windows%2010%20%7C%2011-AWC-0078D4?logo=windows&logoColor=white)
![License](https://img.shields.io/github/license/soubhagyajit/Android-Webcam-Project)
![GitHub Stars](https://img.shields.io/github/stars/soubhagyajit/Android-Webcam-Project?style=social)

<br>

[**Google Play**](https://play.google.com/store/apps/details?id=com.soubhagyajit.awa) · [**Releases**](https://github.com/soubhagyajit/Android-Webcam-Project/releases) · [**Report a Bug**](https://github.com/soubhagyajit/Android-Webcam-Project/issues) · [**Contribute**](https://github.com/soubhagyajit/Android-Webcam-Project/pulls)

</div>

---

> [!IMPORTANT]
> **A milestone achieved!**
>
> AWA (Android Webcam App) is now officially available on Google Play.

## Latest Releases

Two independent applications work together to provide the complete Android Webcam experience.

<table>
<tr>
<td width="50%" align="center" valign="top">

### AWA
**Android Webcam App**

📱 Android · Mobile

The mobile application turns your Android phone into a high-quality video streaming server.

<br>

[![Latest Release](https://img.shields.io/github/v/tag/soubhagyajit/Android-Webcam-Project?filter=a-*&label=Latest%20Release&style=for-the-badge)](https://github.com/soubhagyajit/Android-Webcam-Project/releases)

<br><br>

<a href="https://play.google.com/store/apps/details?id=com.soubhagyajit.awa">
<img src="https://play.google.com/intl/en_us/badges/images/generic/en_badge_web_generic.png" width="160" alt="Get it on Google Play">
</a>

<br>

[View Releases](https://github.com/soubhagyajit/Android-Webcam-Project/releases)

</td>
<td width="50%" align="center" valign="top">

### AWC
**Android Webcam Client**

💻 Desktop · Windows

The desktop client connects to your phone and provides a virtual webcam device for your favourite applications.

<br>

[![Latest Release](https://img.shields.io/github/v/tag/soubhagyajit/Android-Webcam-Project?filter=c-*&label=Latest%20Release&style=for-the-badge)](https://github.com/soubhagyajit/Android-Webcam-Project/releases)

<br><br>

<a href="https://github.com/soubhagyajit/Android-Webcam-Project/releases">
<img src="https://img.shields.io/badge/Download-Windows%20Client-0078D4?style=for-the-badge&logo=windows&logoColor=white" alt="Download Windows Client">
</a>

<br><br>

[View Releases](https://github.com/soubhagyajit/Android-Webcam-Project/releases)

</td>
</tr>
</table>

---

## About the Project

**Android Webcam System** is an open-source project that transforms an Android smartphone into a webcam for desktop computers.

It consists of two independently developed components:

- **AWA (Android Webcam App):** A Kotlin-based Android application responsible for capturing and streaming video.
- **AWC (Android Webcam Client):** A Tauri-based desktop application that connects to the phone and provides virtual webcam functionality.

The system supports both USB and Wi-Fi connections, giving users flexibility between low-latency wired connectivity and wireless convenience.

## What's Included

| Component | Technology | Platform |
|:---|:---|:---|
| AWA – Mobile App | Kotlin | Android |
| AWC – Desktop Client | Tauri | Windows |
| Video Streaming | H.264 / RTSP, MJPEG | USB / Wi-Fi |
| Virtual Webcam | Softcam | Windows |

## Features

### AWA – Android Webcam App

- Up to **4K video resolution**, depending on device capabilities.
- **Microphone audio streaming** over RTSP (48 kHz mono AAC-LC, 128 kbps, hardware echo cancellation & noise suppression) with on-demand permission, live mute/unmute, audio focus/phone call handling, and `GET`/`POST /audio` REST endpoints.
- **Background & screen-off streaming** in H.264 (RTSP) mode via an Android 14+ foreground service (`camera|microphone`) with `PARTIAL_WAKE_LOCK` and low-latency `WifiLock`.
- **Low Latency Mode** (default ON): 1-second keyframe interval, hardware H.264 encoder, 0 B-frames, and capped bitrate.
- Redesigned pro-camera HUD UI with safe-area padding for navigation bars and display cutouts.
- Front and rear camera switching, flash/torch, manual & automatic focus, exposure, and zoom controls.
- USB and Wi-Fi connection modes with mDNS discovery.
- Optimized battery usage and burn-in-safe dim mode.

**Planned**
- Adjustable frame rate (15, 30 and 60 FPS).

### AWC – Desktop Client

- Virtual webcam device (`Softcam`) with instant `Condvar`-based frame handoff.
- **WASAPI audio output** (via `cpal`) for RTSP streams with selectable output device (e.g. VB-Cable / Virtual Audio Cable for OBS Studio), volume slider, mute toggle, **-500 to +500 ms A/V sync offset**, and a 20–60 ms drift-corrected ring buffer for multi-hour sessions.
- **Low Latency Mode** (default ON): FFmpeg `nobuffer`/`low_delay`, minimal probe/analyze time, `AV_CODEC_FLAG_LOW_DELAY` + slice threading, late-frame dropping, and automatic **UDP on Wi-Fi** (with TCP fallback) / **TCP on USB**.
- **Latency Debug Overlay** showing real-time decode, conversion, virtual cam handoff, jitter, dropped frames, and audio buffer/sync telemetry.
- Compatible with OBS Studio, Zoom, Microsoft Teams, Google Meet, Discord and more.
- Clean, modern user interface with live phone & client statistics.
- USB and Wi-Fi connectivity.

### Connection Modes

| USB Mode | Wi-Fi Mode |
|:---|:---|
| Lower latency | Wireless convenience |
| More stable connection | Flexible positioning |
| No Wi-Fi required | Works over a shared network |

---

## Screenshots & Demonstrations

*Screenshots and demonstrations will be added here.*

<!-- Add screenshots using:
![AWA Screenshot](path/to/screenshot.png)
![AWC Screenshot](path/to/screenshot.png)
-->

---

## Installation & Requirements

### System Requirements

| Requirement | Minimum |
|:---|:---|
| Desktop OS | Windows 10 or newer |
| Mobile OS | Android 8.0 or newer |
| Mobile Device | Android phone with a compatible camera |

**Coming to:** Linux (development in progress) and macOS (planned).

### Getting Started

1. Install AWA from [Google Play](https://play.google.com/store/apps/details?id=com.soubhagyajit.awa).
2. Download and install AWC from the [GitHub Releases](https://github.com/soubhagyajit/Android-Webcam-Project/releases) page.
3. Connect both your phone and computer to same Wi-Fi or use a USB cable.
4. Launch both applications and establish the connection.
5. Select the Android Webcam virtual camera in your preferred video application.

---

## Using as a Virtual Webcam

AWC creates a virtual webcam device that can be selected in applications such as:

- Zoom
- Microsoft Teams
- Google Meet
- Discord
- OBS Studio
- Any application that supports webcam input.

### Windows Setup

The virtual webcam should appear automatically in supported video applications.

### Microphone Audio in OBS Studio (Virtual Audio Cable)

When streaming in **H.264 (RTSP)** mode, AWA streams your phone's microphone alongside the video over the same USB or Wi-Fi connection (no physical audio cable required). To route the phone's microphone into OBS Studio:

1. Install a virtual audio cable on Windows such as [VB-Cable](https://vb-audio.com/Cable/) (or Virtual Audio Cable).
2. In **AWC**, enable **Audio Output (RTSP)** and select **`CABLE Input (VB-Audio Virtual Cable)`** (or `Line 1 (Virtual Audio Cable)`) in the **Output Device** dropdown.
3. In **OBS Studio**, add an **Audio Input Capture** source and select **`CABLE Output (VB-Audio Virtual Cable)`** (or `Line 1`).
4. Use AWC's **A/V Sync Offset** slider (`-500 ms` to `+500 ms`) if needed to fine-tune lip sync with a clap test.

> [!NOTE]
> MJPEG mode is video-only and does not carry audio. Switch AWA to **H.264 (RTSP)** for audio streaming.

---

## Configuration

### Video Resolution

Available resolution options depend on your Android device's camera capabilities.

| Resolution | Dimensions | Recommended Usage |
|:---|:---|:---|
| 480p | 640 × 480 | Low bandwidth |
| 720p | 1280 × 720 | Older devices |
| 1080p | 1920 × 1080 | High-quality streaming |
| 4K | 3840 × 2160 | Maximum supported quality |

Change the resolution through the mobile application settings or the relevant configuration in the source code.

---

## Building from Source

### Prerequisites

- Android Studio – for Android development.
- Node.js and Yarn – for the desktop frontend.
- Rust toolchain – for Tauri development.
- Visual Studio C++ Build Tools – for Windows desktop builds.
- On Windows, [vcpkg](https://learn.microsoft.com/vcpkg/get_started/overview) with the FFmpeg development package (headers and import libraries):

  ```powershell
  winget install --id LLVM.LLVM --exact
  git clone https://github.com/microsoft/vcpkg.git "$env:USERPROFILE\vcpkg"
  & "$env:USERPROFILE\vcpkg\bootstrap-vcpkg.bat" -disableMetrics
  $env:VCPKG_ROOT = "$env:USERPROFILE\vcpkg"
  $env:VCPKGRS_TRIPLET = "x64-windows"
  $env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
  setx VCPKG_ROOT $env:VCPKG_ROOT
  setx VCPKGRS_TRIPLET $env:VCPKGRS_TRIPLET
  setx LIBCLANG_PATH $env:LIBCLANG_PATH
  cd CLIENT/tauri-client/src-tauri
  & "$env:VCPKG_ROOT\vcpkg.exe" install --triplet x64-windows --x-install-root="$env:VCPKG_ROOT/installed"
  ```

  Open a new terminal after `setx` so Cargo inherits the variables. The manifest pins FFmpeg 8.1.2 to match `ffmpeg-sys-next` and the bundled FFmpeg 8 runtime DLLs. LLVM supplies `libclang.dll` for bindgen. The checked-in FFmpeg DLLs are runtime files; they do not replace the development libraries needed to compile.

You can use VS Code or your preferred development environment.

### Build AWC – Desktop Client

From the repository root, start the Tauri development app with:

```bash
yarn tauri dev
```

To build a release package, run:

```bash
cd CLIENT/tauri-client

# Install dependencies
yarn install

# Build the Windows application
yarn tauri build
```

### Build AWA – Android App

Open the Android project in Android Studio, configure the Android SDK and required dependencies, and build the application using Gradle.

---

## Troubleshooting

### Connection Issues

**Unable to connect?**

- Check your firewall settings.
- Allow the default ports `8080` and `8554` where applicable.
- Ensure both devices are connected to the same Wi-Fi network in Wi-Fi mode.
- Verify USB debugging is enabled in USB mode.
- Check the connection status in both applications.

### Video Quality Issues

- Lower the resolution to 720p or 480p.
- Prefer USB connectivity for a more stable connection.
- Close other applications accessing the camera.
- Use a 5 GHz Wi-Fi network where available.

---

## Why Android Webcam Project?

| Feature | Android Webcam Project | Typical Alternatives |
|:---|:---:|:---:|
| Price | Free | Varies |
| Resolution | Up to 4K | Often limited in free tiers |
| Open Source | Yes | Often proprietary |
| USB Support | Yes | Varies |
| Wi-Fi Support | Yes | Yes |
| Customization | Full source access | Often limited |
| Privacy | Self-hosted streaming | Varies |
| Advertisements | No | Varies |

*Comparison is indicative and may vary depending on the alternative application and its pricing tier.*

---

## Sponsorship & Support

> [!NOTE]
> **Help bring Android Webcam Project to Apple platforms!**
>
> Android Webcam Project currently supports Android and Windows. Expanding to iOS and macOS is one of the project's ambitions.
>
> Apple development requires access to macOS hardware for building, testing and maintaining the applications.
>
> Sponsorships will help fund the hardware required to bring these platforms to life.

<div align="center">

### Support the Development

<a href="https://ko-fi.com/R5O327R68W">
<img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support me on Ko-fi">
</a>

</div>

---

## Contributing

Android Webcam Project is open source, and contributions are welcome!

You can contribute by:

- 🐛 Reporting bugs and issues.
- 💡 Suggesting new features.
- 🔧 Submitting pull requests.
- 📖 Improving documentation.
- ⭐ Starring the repository.

Please use [GitHub Issues](https://github.com/soubhagyajit/Android-Webcam-Project/issues) to report problems or suggest improvements.

---

## Roadmap

The following are some of the planned improvements and upcoming features.

- [x] Stream while the phone screen is off or locked (RTSP mode via foreground service + WakeLock/WifiLock).
- [x] Background service support (Android 14+ `camera|microphone` foreground service).
- [x] Further UI and layout optimizations (redesigned pro-camera HUD + safe-area padding).
- [x] Audio streaming support (48 kHz mono AAC-LC over RTSP + WASAPI virtual cable output with A/V sync).
- [x] Low-latency streaming pipeline (Low Latency Mode, UDP on Wi-Fi, FFmpeg/decoder/VC optimizations & debug overlay).
- [ ] Recording functionality.
- [x] Android application published on Google Play.

[View all releases](https://github.com/soubhagyajit/Android-Webcam-Project/releases)

---

## License

This project is licensed under the **GNU General Public License v3.0 (GPL-3.0)**.

Copyright © 2026 Soubhagyajit Borah.

Under GPL-3.0:

- You are free to use, modify and distribute the software.
- Commercial use is permitted.
- Distributed modified versions must disclose their source code.
- Derivative works must retain the GPL-3.0 license.

See the [LICENSE](LICENSE) file for the complete terms.

---

## Acknowledgments

- Virtual camera functionality powered by [Softcam](https://github.com/tshino/softcam) by tshino (MIT License).
- Built with Kotlin and Tauri.
- Inspired by DroidCam and similar webcam solutions.
- Made with ❤️ for the open-source community.

---

<div align="center">

### Enjoying Android Webcam Project?

If this project is useful to you, consider giving it a ⭐ on GitHub. Every star, contribution and piece of feedback helps the project grow.

<br>

**Happy Streaming!**

Made with ❤️ and ☕ by developers, for developers.

<br>

[![Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/R5O327R68W)

</div>
