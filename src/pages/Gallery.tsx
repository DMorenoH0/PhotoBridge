import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, errorMessage } from "../api";
import type {
  DeviceInfo,
  LibraryFacets,
  MediaFilter,
  MediaItem,
  MediaPage,
  Section,
  Settings,
} from "../types";
import type { Translator } from "../i18n";
import { formatBytes } from "../i18n";
import {
  IconImages,
  IconSearch,
  IconTransfer,
} from "../components/Icons";
import {
  Badge,
  Button,
  Card,
  EmptyState,
} from "../components/ui";
import Viewer from "../components/Viewer";
import TransferDialog from "../components/TransferDialog";
import MediaGrid from "../components/MediaGrid";
import CompareView from "../components/CompareView";

interface Props {
  t: Translator;
  devices: DeviceInfo[];
  settings: Settings | null;
  onNavigate: (section: Section) => void;
  onToast: (tone: "info" | "good" | "warn" | "error", title: string, text?: string) => void;
}

const PAGE_SIZE = 200;

export default function GalleryPage({
  t,
  devices,
  settings,
  onNavigate,
  onToast,
}: Props) {
  const [mode, setMode] = useState<"library" | "compare">("library");
  const [deviceId, setDeviceId] = useState<string>("");
  const [mediaType, setMediaType] = useState("all");
  const [year, setYear] = useState<string>("");
  const [search, setSearch] = useState("");
  const [sort, setSort] = useState("taken_desc");
  const [duplicatesOnly, setDuplicatesOnly] = useState(false);

  const [page, setPage] = useState<MediaPage | null>(null);
  const [loading, setLoading] = useState(false);
  const [facets, setFacets] = useState<LibraryFacets | null>(null);
  const [selection, setSelection] = useState<Record<string, MediaItem>>({});
  const [viewer, setViewer] = useState<MediaItem | null>(null);
  const [sendOpen, setSendOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const requestId = useRef(0);

  const filter = useMemo<MediaFilter>(
    () => ({
      device_ids: deviceId ? [deviceId] : [],
      media_type: mediaType === "all" ? null : mediaType,
      year: year ? Number(year) : null,
      month: null,
      search: search.trim() ? search.trim() : null,
      album_path: null,
      sort,
      limit: PAGE_SIZE,
      offset: 0,
      only_duplicates: duplicatesOnly,
    }),
    [deviceId, mediaType, year, search, sort, duplicatesOnly],
  );

  const loadFirstPage = useCallback(async () => {
    const ticket = ++requestId.current;
    setLoading(true);
    setError(null);
    try {
      const result = await api.queryMedia(filter);
      if (requestId.current !== ticket) return;
      setPage(result);
    } catch (err) {
      if (requestId.current !== ticket) return;
      setError(errorMessage(err));
    } finally {
      if (requestId.current === ticket) setLoading(false);
    }
  }, [filter]);

  // Debounced search & filter changes.
  useEffect(() => {
    const timer = window.setTimeout(() => {
      void loadFirstPage();
    }, 250);
    return () => window.clearTimeout(timer);
  }, [loadFirstPage]);

  useEffect(() => {
    api
      .mediaFacets(deviceId || null)
      .then(setFacets)
      .catch(() => setFacets(null));
  }, [deviceId, page?.total]);

  const loadMore = useCallback(async () => {
    if (!page || loading) return;
    if (page.items.length >= page.total) return;
    const ticket = requestId.current;
    setLoading(true);
    try {
      const next = await api.queryMedia({
        ...filter,
        offset: page.items.length,
      });
      if (requestId.current !== ticket) return;
      setPage((prev) =>
        prev
          ? {
              ...next,
              items: [...prev.items, ...next.items],
              offset: 0,
            }
          : next,
      );
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [page, loading, filter]);

  const toggleSelect = useCallback((item: MediaItem) => {
    setSelection((prev) => {
      const next = { ...prev };
      if (next[item.id]) {
        delete next[item.id];
      } else {
        next[item.id] = item;
      }
      return next;
    });
  }, []);

  const selectedItems = useMemo(() => Object.values(selection), [selection]);
  const selectedCount = selectedItems.length;

  const selectPage = () => {
    if (!page) return;
    setSelection((prev) => {
      const next = { ...prev };
      for (const item of page.items) next[item.id] = item;
      return next;
    });
  };

  if (mode === "compare") {
    return (
      <div className="page-inner" style={{ gap: 12 }}>
        <Card>
          <div className="toolbar">
            <div className="segmented">
              <button onClick={() => setMode("library")}>
                {t("gallery.mode.library")}
              </button>
              <button className="active" onClick={() => setMode("compare")}>
                {t("gallery.mode.compare")}
              </button>
            </div>
            <div className="spacer" />
            <span className="muted small">{t("gallery.compareHint")}</span>
          </div>
        </Card>
        <CompareView
          t={t}
          devices={devices}
          settings={settings}
          onToast={onToast}
        />
      </div>
    );
  }

  return (
    <div className="page-inner" style={{ gap: 12 }}>
      <Card>
        <div className="toolbar">
          <div className="segmented">
            <button className="active" onClick={() => setMode("library")}>
              {t("gallery.mode.library")}
            </button>
            <button onClick={() => setMode("compare")}>
              {t("gallery.mode.compare")}
            </button>
          </div>
          <select
            value={deviceId}
            onChange={(event) => {
              setDeviceId(event.target.value);
              setSelection({});
            }}
            aria-label={t("gallery.allDevices")}
          >
            <option value="">{t("gallery.allDevices")}</option>
            {devices.map((device) => (
              <option key={device.id} value={device.id}>
                {device.name}
              </option>
            ))}
          </select>

          <select
            value={mediaType}
            onChange={(event) => setMediaType(event.target.value)}
            aria-label={t("gallery.type.all")}
          >
            <option value="all">{t("gallery.type.all")}</option>
            <option value="photo">{t("gallery.type.photo")}</option>
            <option value="video">{t("gallery.type.video")}</option>
            <option value="live">{t("gallery.type.live")}</option>
            <option value="raw">{t("gallery.type.raw")}</option>
            <option value="other">{t("gallery.type.other")}</option>
          </select>

          <select
            value={year}
            onChange={(event) => setYear(event.target.value)}
            aria-label={t("gallery.year.all")}
          >
            <option value="">{t("gallery.year.all")}</option>
            {facets?.years.map((facet) => (
              <option key={facet.year} value={facet.year}>
                {facet.year} ({facet.count})
              </option>
            ))}
          </select>

          <select value={sort} onChange={(event) => setSort(event.target.value)}>
            <option value="taken_desc">{t("gallery.sort.taken_desc")}</option>
            <option value="taken_asc">{t("gallery.sort.taken_asc")}</option>
            <option value="name_asc">{t("gallery.sort.name_asc")}</option>
            <option value="size_desc">{t("gallery.sort.size_desc")}</option>
          </select>

          <label className="row gap-sm small">
            <input
              type="checkbox"
              checked={duplicatesOnly}
              onChange={(event) => setDuplicatesOnly(event.target.checked)}
            />
            {t("gallery.duplicatesOnly")}
          </label>

          <div className="spacer" />
          <div className="row gap-sm">
            <IconSearch width={16} height={16} />
            <input
              type="search"
              placeholder={t("gallery.searchPlaceholder")}
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              style={{ minWidth: 210 }}
            />
          </div>
        </div>
        <div className="row gap-sm wrap" style={{ marginTop: 10 }}>
          <span className="muted small">
            {t("gallery.total", { n: page?.total ?? 0 })}
          </span>
          {facets ? (
            <span className="muted tiny">
              {t("gallery.type.photo")}: {facets.photos} Â· {t("gallery.type.video")}:{" "}
              {facets.videos} Â· {t("gallery.type.live")}: {facets.live_photos} Â·{" "}
              {t("gallery.type.raw")}: {facets.raw} Â· {formatBytes(facets.total_bytes)}
            </span>
          ) : null}
          <div className="spacer" />
          {selectedCount > 0 ? (
            <>
              <Badge tone="info">{t("common.selected", { n: selectedCount })}</Badge>
              <Button size="sm" variant="ghost" onClick={() => setSelection({})}>
                {t("gallery.clearSelection")}
              </Button>
              <Button
                size="sm"
                variant="primary"
                icon={<IconTransfer />}
                onClick={() => setSendOpen(true)}
              >
                {t("gallery.send")}
              </Button>
            </>
          ) : (
            <Button size="sm" variant="ghost" onClick={selectPage} disabled={!page}>
              {t("gallery.selectAll")}
            </Button>
          )}
        </div>
      </Card>

      {error ? <div className="danger-box">{error}</div> : null}

      {page && page.items.length === 0 && !loading ? (
        <Card>
          <EmptyState
            icon={<IconImages />}
            title={t("gallery.empty")}
            hint={t("gallery.emptyHint")}
            action={
              <Button variant="primary" onClick={() => onNavigate("devices")}>
                {t("nav.devices")}
              </Button>
            }
          />
        </Card>
      ) : (
        <MediaGrid
          items={page?.items ?? []}
          selection={selection}
          onToggle={toggleSelect}
          onOpen={setViewer}
          onLoadMore={loadMore}
          hasMore={Boolean(page && page.items.length < page.total)}
          loading={loading}
          t={t}
        />
      )}

      {viewer ? (
        <Viewer
          t={t}
          item={viewer}
          onClose={() => setViewer(null)}
          onSend={() => {
            toggleSelect(viewer);
            setViewer(null);
            setSendOpen(true);
          }}
          onToast={onToast}
        />
      ) : null}

      {sendOpen && selectedCount > 0 ? (
        <TransferDialog
          t={t}
          items={selectedItems}
          devices={devices}
          settings={settings}
          onClose={() => setSendOpen(false)}
          onStarted={() => {
            setSendOpen(false);
            setSelection({});
            onToast("good", t("transfer.started"));
            onNavigate("transfers");
          }}
          onToast={onToast}
        />
      ) : null}
    </div>
  );
}
