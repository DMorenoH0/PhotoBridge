/**
 * Ordering rules for the two-device comparison gallery.
 *
 * The device with more photos is always displayed on the left. Videos only
 * break ties, so a phone with 10 photos stays left of a phone with 9 photos
 * and 500 videos.
 */
export interface LibraryCounts {
  photos: number;
  videos: number;
}

export function libraryWeight(counts: LibraryCounts | null | undefined): number {
  if (!counts) return 0;
  return Math.max(0, counts.photos) * 1_000_000 + Math.max(0, counts.videos);
}

/** True when the right device should be swapped to the left position. */
export function shouldSwapForLargerLibrary(
  left: LibraryCounts | null | undefined,
  right: LibraryCounts | null | undefined,
): boolean {
  return libraryWeight(left) < libraryWeight(right);
}
