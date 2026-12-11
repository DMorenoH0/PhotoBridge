# Troubleshooting

## Where are the logs and data?

```
%LOCALAPPDATA%\org.photobridge.desktop\
  photobridge.db      SQLite index
  logs\               rolling logs
  thumbnails\         cached JPEG thumbnails
  previews\           cached previews used by the viewer
  staging\            temporary transfer files (removed after each item)
```

The Settings page shows these paths, and the `app_info` command returns them.
Attach the newest log file when reporting a bug.

## Android phone is not detected

1. Unlock the phone and change the USB mode from "Charging only" to
   **File transfer / MTP**.
2. Accept any "Allow access to device data" prompt.
3. Try another USB cable (many charge-only cables have no data lines) and
   another port; avoid unpowered hubs.
4. Open Windows Explorer. If the phone is not listed under "This PC",
   PhotoBridge cannot see it either. Open Device Manager and check
   "Portable Devices" for a warning icon; update/reinstall the MTP driver.
5. Some vendor tools (Samsung Smart Switch, Xiaomi Mi Assistant, etc.) take
   exclusive control of the device. Close them.
6. Keep the screen unlocked during browsing and transfers. Some phones drop MTP
   when the screen locks.
7. Click **Refresh** on the Devices page after changing the USB mode.

## iPhone is not detected

Check these in order:

1. **Apple Mobile Device Service is running.** Install the free Apple Devices
   app or iTunes. Open `services.msc` and confirm "Apple Mobile Device Service"
   is started. Without it, no non-Apple tool can see the phone.
2. **libimobiledevice is installed.** The Devices page shows an explicit
   message and install hint when it is missing. Install the MSYS2 package
   `mingw-w64-x86_64-libimobiledevice`, add `C:\msys64\mingw64\bin` to `PATH`,
   or copy the DLLs next to `PhotoBridge.exe`. You can also set
   `PHOTOBRIDGE_LIBIMOBILEDEVICE` to the full DLL path.
3. **Trust the computer.** Unlock the iPhone, tap "Trust" and enter the
   passcode. If you tapped "Don't Trust", reset it with
   Settings → General → Transfer or Reset iPhone → Reset → Reset Location &
   Privacy, then reconnect.
4. **Architecture.** A 32-bit `libimobiledevice.dll` will not load into the
   64-bit app. PhotoBridge reports a loading/architecture error in the device
   message; replace it with a 64-bit build.
5. **Service conflicts.** Close iTunes' device sync windows and any other
   libimobiledevice-based tool; only one process should hold the device.
6. Restart the Apple Mobile Device Service, then reconnect the cable.

## "iPhone is read-only" / cannot choose it as a destination

This is intentional. Free, documented tools expose the iPhone camera roll
read-only. PhotoBridge will never write into the Photos library, delete from it
or create folders on it. Use AirDrop, the Files app or Apple's Devices app to
add photos to an iPhone.

## Thumbnails are missing or show a placeholder

- HEIC/HEIF and some RAW formats need the matching Windows codec. Installing
  "HEIF Image Extensions" / "Raw Image Extension" from the Microsoft Store
  usually fixes decoding.
- Videos need a Windows media codec. MP4/MOV (H.264/HEVC) normally work.
- The original can still be previewed in an external app and will still be
  copied byte-for-byte.
- Clearing the thumbnail cache (Settings) forces regeneration.

## A transfer is stuck on "Paused" or "Needs attention"

- **Paused**: you paused it, or the app closed mid-transfer. Open Transfers and
  click Resume. Resuming restarts that item from the beginning; already
  completed items are not repeated.
- **Needs attention (device_offline)**: the phone disconnected or locked.
  Reconnect/unlock it, refresh Devices, then Resume. The engine never pretends
  a disconnected item succeeded.
- **Needs attention (conflict)**: the destination changed since planning.
  Re-run the transfer so it can show the new conflict.
- **Failed (integrity)**: the source changed during the copy. Try again; do not
  trust a partial file.
- If items keep failing, check free space in the staging directory and on the
  destination, and exclude the app data folder from aggressive antivirus
  scanning.

## Conflicts and duplicates

- Default policy is **Keep both**, which renames the new copy (for example
  `IMG_1 (1).jpg`).
- **Skip** leaves the destination untouched. If indexed BLAKE3 hashes prove the
  content is different, the item is reported as a conflict rather than a
  duplicate.
- **Replace** requires an explicit checkbox in the transfer dialog. Without
  confirmation, the item is skipped. Folder replacements move the previous file
  to the Recycle Bin when possible; device backends may refuse.

## The gallery is slow with a huge library

- The grid is virtualized, but the first full scan of a very large device can
  take minutes. Keep the screen unlocked and connected.
- Set a smaller thumbnail cache or clear it from Settings.
- Filters (device/type/year/search) reduce the query. The app pages results
  instead of loading everything.

## App does not start

- Confirm WebView2 is installed (Windows 11 usually has it; older Windows 10
  may not).
- Check the log file. A missing `libimobiledevice` is reported in the UI and
  never prevents startup; other startup errors are logged.
- If the SQLite database is corrupted, rename `photobridge.db` (the app creates
  a new one). Your photos are never stored in the database, only the index.

## Reporting a bug

Use the GitHub issue template and include:

- Windows version and app version (Home → About).
- Device manufacturer/model and connection mode.
- Whether the device shows in Windows Explorer.
- The operation, expected result and actual result.
- The relevant log excerpt (remove personal file names if you prefer).
