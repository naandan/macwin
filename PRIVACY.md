# Macwin privacy policy

Last updated: 25 December 2026

Macwin has no accounts, no ads and no tracking. The developer receives no data from it.

## What leaves your PC

- **Weather:** the coordinates of the place you chose in Settings are sent to [Open-Meteo](https://open-meteo.com/en/terms) over an encrypted connection to fetch the forecast. Like any web server, it sees your IP address. No name or identifier is sent.
- **Exchange rates:** after you type an amount with a currency in Search, Macwin downloads the current rates from [Exchange Rate API](https://www.exchangerate-api.com) over an encrypted connection, at most twice a day. The server sees your IP address, not what you typed.
- **Web search:** only when you pick "Search the web" in Search, your browser opens Google with the words you typed.

## What is used on your PC only

- **Location:** if you click "Use Current Location", Windows asks for your permission and gives Macwin your position. It is saved in Macwin's settings and used for weather (see above) and prayer times, which are calculated on the PC.
- **Notifications:** if you allow it, Macwin reads Windows notifications to show them in its own style. They are not saved to disk or sent anywhere.
- **Apps, windows and files:** Macwin reads your installed apps, open windows, browser profile names and pictures, and searches file names, to show them in the Dock, the app grid and Search.
- **Background apps:** Macwin reads the icons and tooltips that running apps place in the Windows taskbar, to list them in its menu bar. They are not saved or sent anywhere.
- **Clipboard:** Macwin remembers the last 40 texts you copied so Search can find them. They are kept in memory only and are gone when you quit it. Texts that password managers mark as private are left out. You can turn this off in Settings > Apps & Search.
- **Keyboard:** Windows keeps Win+Tab and Alt+Tab to itself, and gives Space to File Explorer. To use them for Mission Control, the app switcher and Quick Look, Macwin checks each key press for just these shortcuts. No key is recorded, saved or sent. With all three turned off in Settings > Windows & Corners it does not look at the keyboard at all.
- **File previews and widgets:** Quick Look reads the file you select, the Photos widget shows pictures from your Pictures folder, and the Notes widget shows a text file in the settings folder.
- **Media, radios, battery and brightness:** read and controlled through Windows for the notch, menu bar and Control Center.

## Where settings are stored

Settings, how often you open each app (to sort them) and the list of files on the shelf are stored in `%APPDATA%\MacWin`, or in the app's own data folder when installed from the Microsoft Store. Uninstalling the Store version deletes them; otherwise delete the folder.

## Changes and contact

Changes to this policy are published on this page. Questions: open an issue at <https://github.com/naandan/macwin/issues>.
