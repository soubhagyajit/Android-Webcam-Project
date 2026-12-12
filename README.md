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
![Linux](https://img.shields.io/badge/Linux-AWC-FCC624?logo=linux&logoColor=black)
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

💻 Desktop · Windows · Linux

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
| AWC – Desktop Client | Tauri | Windows, Linux |
| Video Streaming | H.264 / RTSP, MJPEG | USB / Wi-Fi |
| Virtual Webcam | Softcam (Windows), v4l2loopback (Linux) | Windows, Linux |

## Features

### AWA – Android Webcam App

- Up to **4K video resolution**, depending on device capabilities.
- Front and rear camera switching.
- Manual and automatic focus controls.
- Exposure control.
- Zoom and camera lens switching.
- USB and Wi-Fi connection modes.
- Real-time connection status.
- Optimized battery usage.

**Planned**
- Adjustable frame rate (15, 30 and 60 FPS).

### AWC – Desktop Client

- Virtual webcam device.
- Compatible with Zoom, Microsoft Teams, Google Meet, OBS Studio, Discord and more.
- Clean, modern user interface.
- Connection statistics.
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
| Desktop OS | Windows 10 or newer, or Linux with v4l2loopback |
| Mobile OS | Android 8.0 or newer |
| Mobile Device | Android phone with a compatible camera |

**Coming to:** macOS (planned).

### Getting Started

1. Install AWA from [Google Play](https://play.google.com/store/apps/details?id=com.soubhagyajit.awa).
2. Download and install AWC from the [GitHub Releases](https://github.com/soubhagyajit/Android-Webcam-Project/releases) page.
3. Connect both your phone and computer to same Wi-Fi or use a USB cable.
4. Launch both applications and establish the connection.
5. Select the Android Webcam virtual camera in your preferred video application.

### USB Connection (Android)

USB mode uses `adb` (Android Debug Bridge), so USB debugging must be on:

1. Open **Settings → About phone** and tap **Build number** seven times. This turns on **Developer options**.
2. Open **Settings → Developer options** and turn on **USB debugging**.
3. Connect the phone with a USB cable. When the phone asks, allow the computer to use debugging.
4. Check the device on the computer:
   - **Linux:** run `adb devices`. The phone must show as `device`. If it shows `unauthorized`, accept the prompt on the phone. If it does not show at all, install the udev rules with `sudo apt install android-sdk-platform-tools-common` and reconnect the cable. The `adb` package is installed with AWC.
   - **Windows:** AWC includes `adb`. If no device shows, install the USB driver for your phone.

Wi-Fi mode does not need USB debugging.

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

### Linux Setup

Install the package:

```bash
sudo apt install ./AWC_1.0.7+3_amd64.deb
```

The package builds the `v4l2loopback` kernel module for your kernel with DKMS, loads it, and loads it again at every boot. You do not need extra packages, a manual `modprobe`, or a reboot.

If the module build fails, install the kernel headers for your kernel and run `sudo dkms autoinstall`.

The camera appears as **AWC Virtual Cam**. AWC finds it automatically, even when it is not `/dev/video0`. If you have more than one loopback device, set `AWC_VIDEO_DEVICE=/dev/videoN` to pick one. The camera then works in OBS Studio, Zoom, Google Meet and other applications that read V4L2 devices.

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
- On Linux, the WebKitGTK, GTK, FFmpeg and Clang development packages:

  ```bash
  sudo apt install build-essential pkg-config libssl-dev \
    libgtk-3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev \
    libavcodec-dev libavdevice-dev libavfilter-dev libavformat-dev libavutil-dev \
    libswresample-dev libswscale-dev libv4l-dev v4l2loopback-dkms clang libclang-dev
  ```

  `libclang` is required by `ffmpeg-sys-next` and `v4l2-sys-mit` to generate bindings. If Cargo cannot find it, set `LIBCLANG_PATH` to the folder that holds `libclang.so`.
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

# Build the application
yarn tauri build
```

On Linux, build the Debian package (or use `--bundles appimage`):

```bash
cd CLIENT/tauri-client

yarn install
yarn tauri build --bundles deb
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
> Android Webcam Project currently supports Android, Windows and Linux. Expanding to iOS and macOS is one of the project's ambitions.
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

- [ ] Stream while the phone screen is off or locked (currently only dim mode is available).
- [ ] Background service support.
- [ ] Further UI and layout optimizations.
- [ ] Audio streaming support.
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
