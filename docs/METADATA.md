# Metadata

PhotoBridge treats the original file as immutable. It **never** rewrites,
converts, resizes, strips or re-encodes a photo or video. A transfer copies the
exact bytes from the source to the destination; EXIF, IPTC, XMP, GPS,
QuickTime/MP4 atoms, HEIC/HEIF containers, RAW/DNG data, Live Photo pairs and
AAE sidecars therefore survive because the file is unchanged.

## What is read

| Data | Source | Used for |
| --- | --- | --- |
| Camera make/model, lens | EXIF / QuickTime `Make`, `Model`, `LensModel` | Gallery details, device headers |
| Capture date/time + timezone | EXIF `DateTimeOriginal`, `OffsetTimeOriginal` | Chronological sort, year/month/day filters |
| Modification/creation dates | Filesystem / device timestamps, QuickTime | Separate fields; never conflated with capture time |
| Dimensions | EXIF pixel tags, else `image` crate | Grid/viewer layout |
| GPS latitude/longitude | EXIF GPS tags | Details panel and map link |
| Duration | QuickTime track info | Video tiles |
| Media type | Extension/MIME + container | Photo / video / RAW / Live Photo |
| Full EXIF object | `nom-exif` | Stored as JSON for the details panel |

The parser is `nom-exif` (MIT). When it cannot read a file, PhotoBridge falls
back to `image::image_dimensions` for still dimensions and records a note
explaining why some fields are unavailable. A metadata failure never blocks a
copy.

## What is preserved

Everything inside the original file:

- **EXIF** (TIFF-based, including MakerNotes as stored).
- **IPTC** and **XMP** packets.
- **GPS** coordinates and altitude.
- **QuickTime/MP4** atoms and track metadata for MOV/MP4.
- **HEIC/HEIF** containers and their metadata.
- **RAW/DNG** files, including embedded previews.
- **Live Photos**: the still and its MOV companion are copied as separate
  original files; the pairing convention is preserved by name.
- **AAE sidecars**: copied unchanged and re-paired by name on the next scan.

PhotoBridge does not embed a watermark, does not "optimise" files and does not
change their timestamps on the destination beyond what the destination
filesystem assigns.

## Date semantics

Three different timestamps are kept separate:

1. **Captured** (`taken_at`, with `taken_tz`): from EXIF/QuickTime when
   available; this is what the gallery sorts by.
2. **Created** (`created_at`): filesystem/device creation time when the
   backend exposes it.
3. **Modified** (`modified_at`): filesystem/device modification time.

If a capture date is missing, PhotoBridge falls back to the file's modification
date and records that the exact capture time is unknown. Dates are stored as
Unix seconds; the timezone offset is stored in minutes when known.

## Integrity, not metadata

Integrity is verified on the **bytes**, not on metadata:

- BLAKE3 is computed while streaming the source into staging.
- The destination is read back and hashed when the backend supports
  `hash_object` (local folders do; WPD/AFC support depends on the device).
- An item is marked `verified` only when both the size and the BLAKE3 hash
  match. A size match alone is never reported as verified.
- If the source changes during a copy (size mismatch), the item fails with an
  `integrity` error instead of producing a mismatched "success".

## Index schema

The `media` table stores: identity (`id`, `device_id`, `object_id`), location
(`parent_id`, `path`, `name`), classification (`ext`, `mime`, `media_type`),
size/dimensions/duration, the three dates above, `hash` (BLAKE3 when known),
camera/lens, GPS, `exif_json`, companion relationship, index time and thumbnail
flag. `media_notes` stores human-readable reasons when metadata was missing or
unreadable.

## Limits

- Some devices do not expose original bytes or reliable timestamps through MTP;
  in that case metadata is read after download and the index is updated.
- Proprietary MakerNotes are stored as-is but not interpreted.
- Edited/derived versions of a photo inside the iPhone Photos database are not
  enumerated; only the original files under `/DCIM` are read.
