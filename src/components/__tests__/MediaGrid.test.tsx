import { describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import MediaGrid from "../MediaGrid";
import type { MediaItem } from "../../types";
import type { Translator } from "../../i18n";

const t = ((key: string) => key) as unknown as Translator;

function item(overrides: Partial<MediaItem> = {}): MediaItem {
  return {
    id: "m1",
    device_id: "d1",
    object_id: "obj1",
    parent_id: null,
    path: null,
    name: "IMG_0001.jpg",
    ext: "jpg",
    mime: "image/jpeg",
    media_type: "photo",
    size: 2048,
    width: 4000,
    height: 3000,
    duration_ms: null,
    taken_at: 1_700_000_000,
    taken_tz: 0,
    created_at: null,
    modified_at: null,
    hash: null,
    camera: null,
    lens: null,
    gps_lat: null,
    gps_lon: null,
    exif_json: null,
    companion_of: null,
    indexed_at: 1_700_000_100,
    has_thumbnail: true,
    is_duplicate: false,
    ...overrides,
  };
}

function renderGrid(onOpen: () => void, onToggle: () => void) {
  return render(
    <MediaGrid
      items={[item()]}
      selection={{}}
      onToggle={onToggle}
      onOpen={onOpen}
      onLoadMore={() => {}}
      hasMore={false}
      loading={false}
      t={t}
      height={400}
    />,
  );
}

describe("MediaGrid click behaviour", () => {
  it("opens the viewer on a single click once the double-click window passes", () => {
    vi.useFakeTimers();
    const onOpen = vi.fn();
    const onToggle = vi.fn();
    renderGrid(onOpen, onToggle);

    fireEvent.click(screen.getByAltText("IMG_0001.jpg"));
    expect(onOpen).not.toHaveBeenCalled();
    expect(onToggle).not.toHaveBeenCalled();

    act(() => {
      vi.advanceTimersByTime(300);
    });
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(onToggle).not.toHaveBeenCalled();
  });

  it("selects on double click and never opens the viewer", () => {
    vi.useFakeTimers();
    const onOpen = vi.fn();
    const onToggle = vi.fn();
    renderGrid(onOpen, onToggle);

    const img = screen.getByAltText("IMG_0001.jpg");
    fireEvent.click(img);
    fireEvent.click(img);

    act(() => {
      vi.advanceTimersByTime(400);
    });
    expect(onToggle).toHaveBeenCalledTimes(1);
    expect(onOpen).not.toHaveBeenCalled();
  });

  it("toggles immediately with Ctrl+click", () => {
    vi.useFakeTimers();
    const onOpen = vi.fn();
    const onToggle = vi.fn();
    renderGrid(onOpen, onToggle);

    fireEvent.click(screen.getByAltText("IMG_0001.jpg"), { ctrlKey: true });
    expect(onToggle).toHaveBeenCalledTimes(1);
    act(() => {
      vi.advanceTimersByTime(400);
    });
    expect(onOpen).not.toHaveBeenCalled();
  });
});
