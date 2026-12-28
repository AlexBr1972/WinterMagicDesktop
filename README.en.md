<p align="center"><strong>English</strong> · <a href="README.md">Русский</a></p>

<h1 align="center"><img src="docs/cover.jpg" width="760" alt="Winter Magic Desktop"></h1>

<p align="center"><strong>Snow on your windows and an interactive winter screen saver</strong></p>
<p align="center"><a href="https://github.com/AlexBr1972/WinterMagicDesktop/releases/latest/download/WinterMagicDesktop.exe"><img src="docs/download-en.png" alt="Free download for Windows x64" width="270"></a></p>
<p align="center">Windows x64 · One EXE · No installation</p>
<p align="center"><a href="https://alexbr1972.github.io/WinterMagicDesktop/en/">Try the snow in your browser</a> · <a href="https://github.com/AlexBr1972/WinterMagicDesktop/releases/latest">Release notes</a></p>

Snow settles on the edges of your windows while you work. Brush it away with the mouse or give the window a shake. For a break, open the screen saver and click the star on the tree to set off fireworks.

![Animation from the app showing snow on a simulated window, a bird and winter characters](docs/desktop.webp)

## Get started

Save [WinterMagicDesktop.exe](https://github.com/AlexBr1972/WinterMagicDesktop/releases/latest/download/WinterMagicDesktop.exe) in a folder of your own, such as a folder in Documents. Double-click the file to open settings. No installation is needed.

On first launch the app uses Russian if your Windows display language is Russian, and English otherwise. Use the button in the upper right to switch languages. The app remembers the language you save.

**Save** turns red when you have unsaved changes. Click **×**, press `Alt` + `F4` or choose **Exit** from the snowflake menu and the app will ask whether to save. **Yes** saves the changes, **No** discards them, and **Cancel** keeps the window open with your edits intact.

The file is unsigned, so Windows may display an unknown publisher warning.

| What you want to do | Where to click | How to stop |
| --- | --- | --- |
| Let it snow while you work | **Desktop → Start overlay** | **Stop overlay** or `Ctrl` + `Alt` + `Shift` + `W` |
| See the full-screen winter scene | **Screen saver → Preview** | `Esc` |

## Snow on your desktop

Turn on **Interactive effects** to brush snow away with the pointer or shake it off a window. Under **Tree and characters**, click **Choose** to pick your favorites. Desktop mode is silent.

Changes appear immediately. Click **Save** to keep them. Press `Esc` to restore the last saved settings across all tabs.

## Screen saver

[See the full-size screen saver preview](docs/preview.png). Drag the snowman around or unwrap a gift under the tree.

Your open windows remain visible behind the snow by default. Turn on **Hide the desktop** to cover them. The screen saver does not lock your computer. Press `Win` + `L` to lock Windows.

The screen saver starts silently. With **Mouse interaction** on, open a gift or press `M` to start the sound. Press `M` again to mute it.

With **Mouse interaction** off, press any key, click or move the mouse to exit.

### Start the screen saver automatically

1. On the **Screen saver** tab, turn on **Start when idle** and choose a delay from 1 to 120 minutes.
2. Click **Save**. The timer works with the panel open or after you click **Minimize to tray**.

The timer pauses while a full-screen app is active, Windows reports video playback, or an app asks Windows to keep the display on. When all three conditions clear, the full delay starts again. Music alone does not pause the timer. If a windowed player neither reports video playback nor requests that the display stay on, the screen saver may still start.

If a Windows screen saver is enabled, the app's timer pauses. Click **Windows screen saver…** to check your settings. If you rely on the Windows screen saver to lock your PC, keep it enabled and use **Preview**.

## Startup and updates

The **About** tab shows the version, author and a link to GitHub. All automatic options on this tab are off by default. Click **Save** to apply your choices.

- **Start in the tray at sign-in** starts the app in the notification area for your Windows account. The idle timer uses your saved settings. Turn on **Start the overlay at sign-in** to see snow right away.
- **Minimize to tray when clicking ×** keeps the app running when you click × or press `Alt` + `F4` in settings. By default, both actions quit the app. Click **Save** to apply your choice.
- **Check GitHub for updates** looks for the latest stable release at startup and once a day. Click **Check now** for a one-time check. The tab shows the result. If Windows allows notifications, the tray icon will also announce new releases.
- **Download and install on exit** downloads the update automatically. Wait for the verification message, then quit the app. The new version takes effect the next time you open it. If you quit before the download finishes, the app checks again at the next launch. To cancel installation, turn this option off and click **Save**.

The app checks the file's SHA-256 against the GitHub release. Both the file and its digest come from GitHub. Only enable automatic installation if you trust the project account. The app needs write access to its folder. It keeps the previous version as `WinterMagicDesktop.<version>.bak`. To restore it, quit the app, move the current EXE to another folder and rename the backup to `WinterMagicDesktop.exe`.

## Return to settings or quit

**Minimize to tray** hides the panel and keeps unsaved changes in memory, even when the overlay and timer are off. Click the snowflake near the clock to reopen it. If you can't see the icon, click the **∧** arrow to show hidden icons.

**To quit the app completely**, right-click the snowflake and choose **Exit**. Quitting stops the overlay and timer regardless of the × setting.

## Move the app

The first time you save, the app creates `WinterMagicDesktop.ini` next to the EXE. Move both files to keep your settings. Windows stores the full startup path separately for each user account. Updating the EXE in the same location under the same name preserves startup.

1. Choose **Exit** from the snowflake menu. Move the EXE and INI to the new folder.
2. Double-click the EXE in its new folder. If startup was enabled and the old EXE is gone, the app shows the old and new paths.
3. Check both paths and click **Yes** to have Windows start the app from the new folder. This takes effect immediately. **No** keeps the existing entry. If the old file is still missing, the app will ask again the next time you launch it manually.

**If both copies are still there**, quit the old copy from the snowflake menu and open the copy you want to use. Under **About**, turn on **Start in the tray at sign-in**. Check both paths and click **Yes**. You can now enable **Start the overlay at sign-in**. Click **Save** to switch the Windows startup entry. Declining or discarding the changes keeps the previous entry. Both folders and their settings stay in place.

If the original drive is disconnected, the path is on a network or the app cannot check whether the file is missing, it will skip the automatic prompt. Before deleting the app, turn off startup, save and quit from the snowflake menu.

Tested on Windows 11 x64. Free to use. [Terms of use](LICENSE.txt) · [Build from source](BUILD.md)
