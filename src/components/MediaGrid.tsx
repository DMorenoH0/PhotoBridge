import { useEffect, useRef, useState } from "react";
import type { MediaItem } from "../types";
import type { Translator } from "../i18n";
import { formatBytes, formatDuration } from "../i18n";
import { IconCheck, IconImages, IconPlay } from "./Icons";
import { Spinner } from "./ui";

const TILE = 176;
const GAP = 10;

interface Props {
  items: MediaItem[];
  selection: Record<string, MediaItem>;
  onToggle: (item: MediaItem) => void;
  onOpen: (item: MediaItem) => void;
  onLoadMore: () => void;
  hasMore: boolean;
  loading: boolean;
  t: Translator;
  height?: number | string;
}

/**
 * Virtualized thumbnail grid shared by the library and the two-panel comparison
 * gallery. Single click opens the viewer, double click (or the check button)
 * toggles selection. Only the visible rows are mounted, so 50k libraries stay
 * responsive.
 */
export default function MediaGrid({
  items,
  selection,
  onToggle,
  onOpen,
  onLoadMore,
  hasMore,
  loading,
  t,
  height = "calc(100vh - 330px)",
}: Props) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(900);
  const [scrollTop, setScrollTop] = useState(0);
  const [heightPx, setHeightPx] = useState(560);
  const [failed, setFailed] = useState<Record<string, boolean>>({});
  const clickRef = useRef<{
    id: string;
    timer: number;
  } | null>(null);

  useEffect(() => {
    const element = containerRef.current;
    if (!element) return;
    const observer = new ResizeObserver(() => {
      setWidth(element.clientWidth);
      setHeightPx(element.clientHeight);
    });
    observer.observe(element);
    setWidth(element.clientWidth);
    setHeightPx(element.clientHeight);
    return () => {
      observer.disconnect();
      if (clickRef.current) window.clearTimeout(clickRef.current.timer);
    };
  }, []);

  const columns = Math.max(1, Math.floor((width + GAP) / (TILE + GAP)));
  const rows = Math.ceil(items.length / columns);
  const rowHeight = TILE + GAP;
  const totalHeight = rows * rowHeight;

  const startRow = Math.max(0, Math.floor(scrollTop / rowHeight) - 2);
  const endRow = Math.min(rows, Math.ceil((scrollTop + heightPx) / rowHeight) + 2);

  const visible: { item: MediaItem; index: number }[] = [];
  for (let row = startRow; row < endRow; row += 1) {
    for (let col = 0; col < columns; col += 1) {
      const index = row * columns + col;
      if (index >= items.length) break;
      visible.push({ item: items[index], index });
    }
  }

  const handleScroll = () => {
    const element = containerRef.current;
    if (!element) return;
    setScrollTop(element.scrollTop);
    if (
      hasMore &&
      !loading &&
      element.scrollTop + element.clientHeight > totalHeight - rowHeight * 3
    ) {
      onLoadMore();
    }
  };

  const handleTileClick = (
    event: React.MouseEvent,
    item: MediaItem,
  ) => {
    if (event.ctrlKey || event.metaKey || event.shiftKey) {
      if (clickRef.current) {
        window.clearTimeout(clickRef.current.timer);
        clickRef.current = null;
      }
      onToggle(item);
      return;
    }
    const pending = clickRef.current;
    if (pending && pending.id === item.id) {
      window.clearTimeout(pending.timer);
      clickRef.current = null;
      onToggle(item);
      return;
    }
    if (pending) window.clearTimeout(pending.timer);
    const timer = window.setTimeout(() => {
      clickRef.current = null;
      onOpen(item);
    }, 230);
    clickRef.current = { id: item.id, timer };
  };

  return (
    <div
      className="gallery-grid"
      ref={containerRef}
      onScroll={handleScroll}
      style={{
        height,
        minHeight: 280,
        overflowY: "auto",
        overflowX: "hidden",
        border: "1px solid var(--border)",
        borderRadius: 12,
        background: "var(--bg-elevated)",
        padding: 8,
      }}
    >
      <div className="gallery-canvas" style={{ height: totalHeight }}>
        {visible.map(({ item, index }) => {
          const row = Math.floor(index / columns);
          const col = index % columns;
          const selected = Boolean(selection[item.id]);
          return (
            <div
              key={item.id}
              className="tile"
              style={{
                width: TILE,
                height: TILE,
                left: col * (TILE + GAP),
                top: row * rowHeight,
              }}
            >
              <div
                className={`tile-inner ${selected ? "selected" : ""}`}
                role="button"
                tabIndex={0}
                onClick={(event) => handleTileClick(event, item)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") onOpen(item);
                  if (event.key === " ") {
                    event.preventDefault();
                    onToggle(item);
                  }
                }}
              >
                {failed[item.id] ? (
                  <div className="tile-placeholder">
                    <IconImages />
                  </div>
                ) : (
                  <img
                    src={`http://pb.localhost/thumb/${encodeURIComponent(
                      item.id,
                    )}?size=512`}
                    alt={item.name}
                    loading="lazy"
                    onError={() =>
                      setFailed((prev) => ({ ...prev, [item.id]: true }))
                    }
                  />
                )}
                <div className="tile-badges">
                  {item.media_type === "live_photo" ? (
                    <span className="type-chip">{t("viewer.livePhoto")}</span>
                  ) : item.media_type === "raw" ? (
                    <span className="type-chip">RAW</span>
                  ) : null}
                </div>
                <button
                  className={`tile-check ${selected ? "on" : ""}`}
                  aria-label={t("common.selected", { n: 1 })}
                  onClick={(event) => {
                    event.stopPropagation();
                    if (clickRef.current) {
                      window.clearTimeout(clickRef.current.timer);
                      clickRef.current = null;
                    }
                    onToggle(item);
                  }}
                >
                  {selected ? <IconCheck width={14} height={14} /> : null}
                </button>
                {item.media_type === "video" ||
                item.media_type === "live_photo" ? (
                  <div className="tile-play">
                    <IconPlay width={34} height={34} />
                  </div>
                ) : null}
                <div className="tile-overlay">
                  <div className="row gap-sm" style={{ minWidth: 0, flex: 1 }}>
                    <span className="clip">{item.name}</span>
                  </div>
                  {item.duration_ms ? (
                    <span className="tiny nowrap">
                      {formatDuration(item.duration_ms / 1000)}
                    </span>
                  ) : item.size ? (
                    <span className="tiny nowrap">{formatBytes(item.size)}</span>
                  ) : null}
                </div>
              </div>
            </div>
          );
        })}
      </div>
      {loading ? (
        <div style={{ padding: 12 }}>
          <Spinner label={t("gallery.loadingMore")} />
        </div>
      ) : null}
    </div>
  );
}
