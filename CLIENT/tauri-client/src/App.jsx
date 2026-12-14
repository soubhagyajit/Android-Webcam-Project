import "./App.css";
import Home from "./pages/Home";
import Installer from "./components/Installer";
import About from "./components/About";
import { BrowserRouter, Routes, Route } from "react-router-dom";
import {
  getAllWindows,
  getCurrentWindow,
  Window,
} from "@tauri-apps/api/window";
import { CheckMenuItem, Menu, MenuItem, Submenu } from "@tauri-apps/api/menu";
import { emit } from "@tauri-apps/api/event";
import { exit, relaunch } from "@tauri-apps/plugin-process";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useEffect, useState } from "react";
import { Webview } from "@tauri-apps/api/webview";
import { load } from "@tauri-apps/plugin-store";
import { invoke } from "@tauri-apps/api/core";

function App() {
  const [isFirstRun, setIsFirstRun] = useState(null);

  const setupMenu = async () => {
    const settings = await load("settings.json", { autoSave: false });
    let showStats = await settings.get("showStats");
    if (typeof showStats !== "boolean") showStats = true;
    const showStatsItem = await CheckMenuItem.new({
      id: "show-stats",
      text: "Show Stats",
      checked: showStats,
      action: async () => {
        showStats = !showStats;
        await showStatsItem.setChecked(showStats);
        await settings.set("showStats", showStats);
        await settings.save();
        await emit("stats-visibility-changed", { showStats });
      },
    });

    const menu = await Menu.new({
      items: [
        {
          id: "file",
          text: "File",
          items: [
            await MenuItem.new({
              id: "quit",
              text: "Quit",
              action: () => exit(0),
            }),
            await MenuItem.new({
              id: "restart",
              text: "Restart",
              action: () => relaunch(),
            }),
          ],
        },
        {
          id: "tools",
          text: "Tools",
          items: [
            showStatsItem,
            await MenuItem.new({
              id: "setup",
              text: "Run Setup Again",
              action: () => startAutoInstall(),
            }),
          ],
        },
        {
          id: "help",
          text: "Help",
          items: [
            await MenuItem.new({
              id: "about",
              text: "About",
              action: () => openAboutWindow(),
            }),
          ],
        },
      ],
    });

    const mainWindow = await Window.getByLabel("main");
    if (mainWindow) {
      await menu.setAsWindowMenu(mainWindow);
    }
  };

  const openAboutWindow = async () => {
    const existing = await WebviewWindow.getByLabel("About");
    if (existing) {
      await existing.setFocus();
      return;
    }

    new WebviewWindow("About", {
      url: "/about",
      title: "About AWC",
      width: 440,
      height: 540,
      center: true,
      resizable: false,
    });
  };
  useEffect(() => {
    // App is mounted in each webview; only the main client owns the menu and setup flow.
    if (getCurrentWindow().label !== "main") return;

    setupMenu();

    // Keep the feed alive when the window is closed, but only when the tray
    // icon exists to reopen it.
    const mainWindow = getCurrentWindow();
    let unlistenClose = null;
    mainWindow
      .onCloseRequested(async (event) => {
        let trayAvailable = false;
        try {
          trayAvailable = await invoke("tray_available");
        } catch (error) {
          console.warn("Could not check the tray icon:", error);
        }
        if (!trayAvailable) return;
        event.preventDefault();
        await mainWindow.hide();
      })
      .then((unlisten) => {
        unlistenClose = unlisten;
      });

    const initStore = async () => {
      const store = await load("settings.json", { autoSave: false });
      const value = await store.get("isFirstRun")
      setIsFirstRun(value);
      // console.log("isFirstRun: ", value);
      if (value || value === undefined || value === null) {
        await store.set("isFirstRun", true);
        await startAutoInstall().then(async () => {
          await store.set("isFirstRun", false);
        });
      }
      else {
        // console.log("Not first run");
      }

      await store.save();
    };

    initStore();

    return () => {
      if (unlistenClose) unlistenClose();
    };
  }, []);

  // weird tauri problem, you have to reapply menu after focus changed, because the event listeners transfers to the new window
  // and after closing that window, all the listeners are gone. The solutions I found was
  // - creating the menu is Rust and listen for events, or
  // - reapply the menu again.
  // If anyone know/find better approach, please let me know

  const startAutoInstall = async () => {
    console.log("Entered installer window creation.");
    const installerWindow = new WebviewWindow("Installer", {
      url: "/installer",
      width: 480,
      height: 640,
      center: true,
      decorations: false,
    });

    const existing = await Window.getByLabel("Installer");
    if (existing) {
      await existing.setFocus();
      return;
    }

    installerWindow.once("tauri://created", async () => {
      console.log("Installer window created");
    });

    installerWindow.once("tauri://error", (e) => {
      console.error("Failed to create installer window", e);
    });
    installerWindow.once("tauri://destroyed", () => {
      console.log("Installer closed");
      setupMenu();
    });
  };

  return (
    <BrowserRouter>
      <Routes>
        <Route path="/" element={<Home />} />
        <Route path="/installer" element={<Installer />} />
        <Route path="/about" element={<About />} />
      </Routes>
    </BrowserRouter>
  );
}

export default App;
