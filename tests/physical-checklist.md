# Physical-device checklist

Use this checklist before claiming hardware support. Record the date, Windows
version, device model, app version and the result for each step. Attach the
relevant log excerpt. Keep in mind that no step here has been completed by the
maintainers of this repository yet.

## Preparation

- [ ] Windows 10 22H2 or Windows 11, fully updated.
- [ ] WebView2 installed.
- [ ] `npm run tauri build` produced an installer and it installed cleanly.
- [ ] A local folder with known photos/videos exists for comparison.
- [ ] A second local folder is available as destination.

## Android (WPD/MTP)

- [ ] Connect the phone with a data-capable USB cable.
- [ ] Unlock it and choose "File transfer / Transfer files".
- [ ] The phone appears on the Devices page with manufacturer/model and storage.
- [ ] Browse a folder; entries load without freezing the UI.
- [ ] Open a photo: thumbnail and full preview render.
- [ ] Play a video in the viewer.
- [ ] Download one photo to a local folder; compare BLAKE3 with the original
      (the app reports verified when read-back is available).
- [ ] Upload one photo from a local folder to the phone; confirm it appears in
      the phone's gallery or file manager.
- [ ] Create a folder on the phone and upload into it.
- [ ] Delete one uploaded file with explicit confirmation; confirm it is gone.
- [ ] Start a multi-hundred-item transfer; check progress, speed and ETA.
- [ ] Pause, wait, resume; confirm completed items are not repeated and the
      paused item restarts from the beginning.
- [ ] Cancel a running transfer; confirm no partial file is left at the
      destination and the source is untouched.
- [ ] Unplug the cable mid-transfer. Confirm the item becomes `Needs attention`
      (not completed), then reconnect and resume.
- [ ] Lock the phone mid-transfer and confirm the error message is
      comprehensible and retryable.
- [ ] Rescan the device and confirm stale entries disappear without touching
      files on disk.
- [ ] Select the whole library, transfer to a local folder, and verify the
      counts and total size in the preflight summary.

## Android → Android (if two devices are available)

- [ ] Both devices appear and can be selected as source/destination.
- [ ] Plan a transfer and inspect conflicts/duplicates.
- [ ] Copy a photo from one phone to the other via the PC staging area.
- [ ] Confirm the destination phone shows the file and its metadata.
- [ ] Test Skip, Keep both and Replace (with consent) policies.

## iPhone (read-only)

Prerequisites: Apple Mobile Device Service running, 64-bit libimobiledevice
installed, phone trusted.

- [ ] The Devices page reports the iPhone with name/storage, read-only badge.
- [ ] Browse `/DCIM`; folders and originals load.
- [ ] Open a HEIC photo; thumbnail either renders (codec installed) or shows a
      clear placeholder.
- [ ] Download a HEIC/JPG and a MOV; compare BLAKE3 with the original.
- [ ] Download a Live Photo pair; confirm both files arrive and are re-paired.
- [ ] Transfer iPhone → local folder with a whole-library bulk selection.
- [ ] Confirm the iPhone is **not** offered as a destination anywhere (Devices,
      Compare, TransferDialog).
- [ ] Attempt a direct request if possible; confirm it is rejected with the
      "iPhone libraries are read-only" message.
- [ ] Unplug the iPhone mid-read; confirm the UI reports device offline and
      does not crash.
- [ ] Trigger the missing-runtime message by renaming the DLL directory; confirm
      the app still starts and shows the install hint.

## Comparison gallery

- [ ] Connect/add two devices with different library sizes.
- [ ] The device with more photos is on the left.
- [ ] Headers show real manufacturer/model and photo/video counts.
- [ ] Panels scroll independently and stay responsive.
- [ ] Single click opens the fullscreen viewer; double click selects without
      opening the viewer.
- [ ] Bulk select all / photos / videos per panel, and "both".
- [ ] Transfer left → right and right → left; confirm the preflight summary
      (count, size, conflicts) and that iPhone destinations are disabled.
- [ ] Large library: a device with 10,000+ items still scrolls smoothly.

## Results

```
Date:
Windows:
App version:
Android device(s):
iPhone model:
libimobiledevice version:
Passed:
Failed / notes:
Log file:
```
