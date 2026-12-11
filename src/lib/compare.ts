/**
 * Ordering rules for the two-device comparison gallery.
 *
 * The device with the larger library is always displayed on the left. "Larger"
 * means the total number of photos + videos; the photo count breaks ties so the
 * order is stable and deterministic.
 */
export interface LibraryCounts {
  photos: number;
  videos: number;
}

export function libraryWeight(counts: LibraryCounts | null | undefined): number {
  if (!counts) return 0;
  const photos = Math.max(0, counts.photos);
  const videos = Math.max(0, counts.videos);
  return (photos + videos) * 1_000_000 + photos;
}

/** True when the right device should be swapped to the left position. */
export function shouldSwapForLargerLibrary(
  left: LibraryCounts | null | undefined,
  right: LibraryCounts | null | undefined,
): boolean {
  return libraryWeight(left) < libraryWeight(right);
}
