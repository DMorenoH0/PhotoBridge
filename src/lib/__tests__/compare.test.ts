import { describe, expect, it } from "vitest";
import {
  libraryWeight,
  shouldSwapForLargerLibrary,
} from "../compare";

describe("comparison gallery ordering", () => {
  it("keeps the larger photo library on the left", () => {
    expect(
      shouldSwapForLargerLibrary(
        { photos: 10, videos: 0 },
        { photos: 5, videos: 0 },
      ),
    ).toBe(false);
    expect(
      shouldSwapForLargerLibrary(
        { photos: 5, videos: 0 },
        { photos: 10, videos: 0 },
      ),
    ).toBe(true);
  });

  it("orders by total library size, with photos as the tie-breaker", () => {
    // A phone with many videos has the larger library and moves left.
    expect(
      shouldSwapForLargerLibrary(
        { photos: 10, videos: 0 },
        { photos: 9, videos: 500 },
      ),
    ).toBe(true);
    expect(
      shouldSwapForLargerLibrary(
        { photos: 3, videos: 40 },
        { photos: 4, videos: 0 },
      ),
    ).toBe(false);
    // Equal totals: more photos wins.
    expect(
      shouldSwapForLargerLibrary(
        { photos: 4, videos: 2 },
        { photos: 5, videos: 1 },
      ),
    ).toBe(true);
  });

  it("treats missing facets as an empty library", () => {
    expect(libraryWeight(null)).toBe(0);
    expect(libraryWeight(undefined)).toBe(0);
    expect(
      shouldSwapForLargerLibrary(undefined, { photos: 1, videos: 0 }),
    ).toBe(true);
    expect(
      shouldSwapForLargerLibrary({ photos: 0, videos: 0 }, null),
    ).toBe(false);
  });
});
