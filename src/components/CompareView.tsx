import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, errorMessage } from "../api";
import type {
  DeviceInfo,
  LibraryFacets,
  MediaFilter,
  MediaItem,
  MediaPage,
  Settings,
} from "../types";
import type { Translator } from "../i18n";
import { formatBytes, kindLabel } from "../i18n";
import {
  IconAlert,
  IconImages,
  IconTransfer,
} from "../components/Icons";
import {
  Badge,
  Button,
  Card,
  EmptyState,
  Spinner,
} from "../components/ui";
import MediaGrid from "../components/MediaGrid";
import Viewer from "../components/Viewer";
import TransferDialog from "../components/TransferDialog";
import { shouldSwapForLargerLibrary } from "../lib/compare";

const PAGE_SIZE = 200;
const BULK_PAGE = 1000;

type BulkMode = "all" | "photo" | "video";

interface Props {
  t: Translator;
  devices: DeviceInfo[];
  settings: Settings | null;
  onToast: (
    tone: "info" | "good" | "warn" | "error",
    title: string,
    text?: string,
  ) => void;
}

/**
 * Two-device comparative gallery. The device with the larger photo library is
 * always shown on the left, as specified. Each panel has its own scroll,
 * paging and selection; the selection is keyed by device id so it survives
 * swapping panels.
 */
export default function CompareView({ t, devices, settings, onToast }: Props) {
  const [deviceA, setDeviceA] = useState(devices[0]?.id ?? "");
  const [deviceB, setDeviceB] = useState(devices[1]?.id ?? "");
  const [facets, setFacets] = useState<Record<string, LibraryFacets | null>>({});
  const [selections, setSelections] = useState<
    Record<string, Record<string, MediaItem>>
  >({});
  const [viewer, setViewer] = useState<MediaItem | null>(null);
  const [bulkBusy, setBulkBusy] = useState<string | null>(null);
  const [send, setSend] = useState<{
    items: MediaItem[];
    destId: string;
  } | null>(null);

  useEffect(() => {
    if (!deviceA && devices[0]) setDeviceA(devices[0].id);
    if (!deviceB && devices[1]) setDeviceB(devices[1].id);
    if (deviceA && deviceA === deviceB) {
      const alternative = devices.find((device) => device.id !== deviceA);
      if (alternative) setDeviceB(alternative.id);
    }
  }, [devices, deviceA, deviceB]);

  useEffect(() => {
    let cancelled = false;
    const ids = [deviceA, deviceB].filter(Boolean);
    if (ids.length === 0) return;
    (async () => {
      const next: Record<string, LibraryFacets | null> = {};
      for (const id of ids) {
        next[id] = await api.mediaFacets(id).catch(() => null);
      }
      if (!cancelled) {
        setFacets((prev) => ({ ...prev, ...next }));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [deviceA, deviceB]);

  const deviceAById = devices.find((device) => device.id === deviceA) ?? null;
  const deviceBById = devices.find((device) => device.id === deviceB) ?? null;

  // Requirement: the device with more photos is displayed on the left.
  const swap = Boolean(
    deviceAById &&
      deviceBById &&
      shouldSwapForLargerLibrary(facets[deviceA], facets[deviceB]),
  );
  const leftDevice = swap ? deviceBById : deviceAById;
  const rightDevice = swap ? deviceAById : deviceBById;
  const leftFacets = leftDevice ? facets[leftDevice.id] : null;
  const rightFacets = rightDevice ? facets[rightDevice.id] : null;

  const selectedFor = useCallback(
    (deviceId: string) => selections[deviceId] ?? {},
    [selections],
  );

  const toggle = (deviceId: string, item: MediaItem) => {
    setSelections((prev) => {
      const current = { ...(prev[deviceId] ?? {}) };
      if (current[item.id]) delete current[item.id];
      else current[item.id] = item;
      return { ...prev, [deviceId]: current };
    });
  };

  const clearDevice = (deviceId: string) =>
    setSelections((prev) => ({ ...prev, [deviceId]: {} }));

  const fetchAll = useCallback(
    async (deviceId: string, mode: BulkMode): Promise<MediaItem[]> => {
      const filter: MediaFilter = {
        device_ids: [deviceId],
        media_type: mode === "all" ? null : mode,
        year: null,
        month: null,
        search: null,
        album_path: null,
        sort: "taken_desc",
        limit: BULK_PAGE,
        offset: 0,
        only_duplicates: false,
      };
      const collected: MediaItem[] = [];
      let offset = 0;
      for (let guard = 0; guard < 200; guard += 1) {
        const page = await api.queryMedia({ ...filter, offset });
        collected.push(...page.items);
        offset += page.items.length;
        if (page.items.length === 0 || collected.length >= page.total) break;
      }
      return collected;
    },
    [],
  );

  const bulkSelect = useCallback(
    async (device: DeviceInfo, mode: BulkMode) => {
      const key = `${device.id}:${mode}`;
      setBulkBusy(key);
      try {
        const items = await fetchAll(device.id, mode);
        setSelections((prev) => ({
          ...prev,
          [device.id]: Object.fromEntries(items.map((item) => [item.id, item])),
        }));
        onToast(
          "good",
          device.name,
          t("common.selected", { n: items.length }),
        );
      } catch (err) {
        onToast("error", t("error.title"), errorMessage(err));
      } finally {
        setBulkBusy(null);
      }
    },
    [fetchAll, onToast, t],
  );

  const bulkBoth = useCallback(async () => {
    if (!leftDevice || !rightDevice) return;
    setBulkBusy("both");
    try {
      const [leftItems, rightItems] = await Promise.all([
        fetchAll(leftDevice.id, "all"),
        fetchAll(rightDevice.id, "all"),
      ]);
      setSelections((prev) => ({
        ...prev,
        [leftDevice.id]: Object.fromEntries(
          leftItems.map((item) => [item.id, item]),
        ),
        [rightDevice.id]: Object.fromEntries(
          rightItems.map((item) => [item.id, item]),
        ),
      }));
      onToast(
        "good",
        t("gallery.compareBoth"),
        t("common.selected", { n: leftItems.length + rightItems.length }),
      );
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    } finally {
      setBulkBusy(null);
    }
  }, [fetchAll, leftDevice, onToast, rightDevice, t]);

  const openSend = (source: DeviceInfo, dest: DeviceInfo) => {
    const selected = Object.values(selections[source.id] ?? {});
    if (selected.length === 0) {
      onToast("warn", t("error.noSelection"));
      return;
    }
    if (!dest.capabilities.write) {
      onToast("warn", t("transfer.noDestination"), dest.name);
      return;
    }
    setSend({ items: selected, destId: dest.id });
  };

  if (devices.length < 2) {
    return (
      <Card>
        <EmptyState
          icon={<IconImages />}
          title={t("gallery.compareNeedsTwo")}
          hint={t("gallery.compareNeedsTwoHint")}
        />
      </Card>
    );
  }

  return (
    <>
      <Card>
        <div className="toolbar">
          <span className="small muted">{t("gallery.comparePair")}</span>
          <select value={deviceA} onChange={(event) => setDeviceA(event.target.value)}>
            {devices
              .filter((device) => device.id !== deviceB)
              .map((device) => (
                <option key={device.id} value={device.id}>
                  {device.name}
                </option>
              ))}
          </select>
          <span className="muted">↔</span>
          <select value={deviceB} onChange={(event) => setDeviceB(event.target.value)}>
            {devices
              .filter((device) => device.id !== deviceA)
              .map((device) => (
                <option key={device.id} value={device.id}>
                  {device.name}
                </option>
              ))}
          </select>
          <div className="spacer" />
          <Button
            size="sm"
            variant="ghost"
            icon={<IconImages />}
            loading={bulkBusy === "both"}
            onClick={bulkBoth}
          >
            {t("gallery.compareBoth")}
          </Button>
        </div>
        <div className="row gap-sm wrap small" style={{ marginTop: 8 }}>
          <Badge tone="info">{t("gallery.compareOrder")}</Badge>
          <span className="muted">{t("gallery.compareHint")}</span>
        </div>
      </Card>

      <div className="compare-panels">
        <ComparePanel
          t={t}
          device={leftDevice}
          facets={leftFacets}
          selection={leftDevice ? selectedFor(leftDevice.id) : {}}
          onToggle={(item) => leftDevice && toggle(leftDevice.id, item)}
          onOpen={setViewer}
          onClear={() => leftDevice && clearDevice(leftDevice.id)}
          onBulk={(mode) => leftDevice && bulkSelect(leftDevice, mode)}
          bulkBusy={Boolean(bulkBusy?.startsWith(leftDevice?.id ?? "__"))}
          other={rightDevice}
          onSend={() => leftDevice && rightDevice && openSend(leftDevice, rightDevice)}
          side="left"
        />
        <ComparePanel
          t={t}
          device={rightDevice}
          facets={rightFacets}
          selection={rightDevice ? selectedFor(rightDevice.id) : {}}
          onToggle={(item) => rightDevice && toggle(rightDevice.id, item)}
          onOpen={setViewer}
          onClear={() => rightDevice && clearDevice(rightDevice.id)}
          onBulk={(mode) => rightDevice && bulkSelect(rightDevice, mode)}
          bulkBusy={Boolean(bulkBusy?.startsWith(rightDevice?.id ?? "__"))}
          other={leftDevice}
          onSend={() => leftDevice && rightDevice && openSend(rightDevice, leftDevice)}
          side="right"
        />
      </div>

      {viewer ? (
        <Viewer
          t={t}
          item={viewer}
          onClose={() => setViewer(null)}
          onSend={() => {
            const device = devices.find((entry) => entry.id === viewer.device_id);
            const other = device?.id === leftDevice?.id ? rightDevice : leftDevice;
            if (!device || !other) return;
            if (!other.capabilities.write) {
              onToast("warn", t("transfer.noDestination"), other.name);
              return;
            }
            if (!selections[device.id]?.[viewer.id]) {
              toggle(device.id, viewer);
            }
            setViewer(null);
            const items = Object.values({
              ...(selections[device.id] ?? {}),
              [viewer.id]: viewer,
            });
            setSend({ items, destId: other.id });
          }}
          onToast={onToast}
        />
      ) : null}

      {send ? (
        <TransferDialog
          t={t}
          items={send.items}
          devices={devices}
          settings={settings}
          initialDestDeviceId={send.destId}
          onClose={() => setSend(null)}
          onStarted={() => {
            const sourceId = send.items[0]?.device_id;
            if (sourceId) clearDevice(sourceId);
            setSend(null);
            onToast("good", t("transfer.started"));
          }}
          onToast={onToast}
        />
      ) : null}
    </>
  );
}

function ComparePanel({
  t,
  device,
  facets,
  selection,
  onToggle,
  onOpen,
  onClear,
  onBulk,
  bulkBusy,
  other,
  onSend,
  side,
}: {
  t: Translator;
  device: DeviceInfo | null;
  facets: LibraryFacets | null | undefined;
  selection: Record<string, MediaItem>;
  onToggle: (item: MediaItem) => void;
  onOpen: (item: MediaItem) => void;
  onClear: () => void;
  onBulk: (mode: BulkMode) => void;
  bulkBusy: boolean;
  other: DeviceInfo | null;
  onSend: () => void;
  side: "left" | "right";
}) {
  const [page, setPage] = useState<MediaPage | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestId = useRef(0);

  const loadFirst = useCallback(async () => {
    if (!device) return;
    const ticket = ++requestId.current;
    setLoading(true);
    setError(null);
    try {
      const result = await api.queryMedia({
        device_ids: [device.id],
        media_type: null,
        year: null,
        month: null,
        search: null,
        album_path: null,
        sort: "taken_desc",
        limit: PAGE_SIZE,
        offset: 0,
        only_duplicates: false,
      });
      if (requestId.current !== ticket) return;
      setPage(result);
    } catch (err) {
      if (requestId.current !== ticket) return;
      setPage(null);
      setError(errorMessage(err));
    } finally {
      if (requestId.current === ticket) setLoading(false);
    }
  }, [device]);

  useEffect(() => {
    setPage(null);
    setError(null);
    void loadFirst();
  }, [loadFirst]);

  const loadMore = useCallback(async () => {
    if (!device || !page || loading) return;
    if (page.items.length >= page.total) return;
    const ticket = requestId.current;
    setLoading(true);
    try {
      const next = await api.queryMedia({
        device_ids: [device.id],
        media_type: null,
        year: null,
        month: null,
        search: null,
        album_path: null,
        sort: "taken_desc",
        limit: PAGE_SIZE,
        offset: page.items.length,
        only_duplicates: false,
      });
      if (requestId.current !== ticket) return;
      setPage((prev) =>
        prev
          ? { ...next, items: [...prev.items, ...next.items], offset: 0 }
          : next,
      );
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [device, page, loading]);

  const selectedCount = Object.keys(selection).length;
  const selectedBytes = useMemo(
    () =>
      Object.values(selection).reduce(
        (total, item) => total + (item.size ?? 0),
        0,
      ),
    [selection],
  );

  const writable = Boolean(other?.capabilities.write);

  return (
    <Card className="compare-panel" style={{ padding: 14 }}>
      <header className="compare-panel-head">
        <div className="row gap-sm wrap">
          <h2 className="clip">{device?.name ?? t("common.none")}</h2>
          <Badge tone={side === "left" ? "info" : "neutral"}>
            {side === "left" ? "◀" : "▶"}
          </Badge>
        </div>
        <div className="muted small">
          {device
            ? [device.manufacturer, device.model]
                .filter(Boolean)
                .join(" · ") || kindLabel(t, device.kind)
            : "—"}
        </div>
        <div className="row gap-sm wrap small" style={{ marginTop: 6 }}>
          <Badge tone="info">
            {t("gallery.type.photo")}: {facets?.photos ?? page?.total ?? 0}
          </Badge>
          <Badge tone="neutral">
            {t("gallery.type.video")}: {facets?.videos ?? 0}
          </Badge>
          <Badge tone="good">
            {t("common.selected", { n: selectedCount })}
          </Badge>
          {selectedCount > 0 ? (
            <span className="muted tiny">{formatBytes(selectedBytes)}</span>
          ) : null}
        </div>
        <div className="row gap-sm wrap" style={{ marginTop: 8 }}>
          <Button
            size="sm"
            variant="ghost"
            loading={bulkBusy}
            onClick={() => onBulk("all")}
          >
            {t("gallery.compareAll")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => onBulk("photo")}>
            {t("gallery.type.photo")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => onBulk("video")}>
            {t("gallery.type.video")}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            disabled={selectedCount === 0}
            onClick={onClear}
          >
            {t("gallery.clearSelection")}
          </Button>
          <div className="spacer" />
          <Button
            size="sm"
            variant="primary"
            icon={<IconTransfer />}
            disabled={!writable || selectedCount === 0}
            onClick={onSend}
            title={
              writable
                ? t("transfer.title")
                : t("transfer.noDestinationHint")
            }
          >
            {side === "left" ? "→" : "←"}
          </Button>
        </div>
        {!writable && other ? (
          <div className="warn-box" style={{ marginTop: 8 }}>
            <span className="row gap-sm">
              <IconAlert width={14} height={14} />
              <span>{t("transfer.noDestination")}</span>
            </span>
          </div>
        ) : null}
      </header>

      {error ? <div className="danger-box">{error}</div> : null}

      {page && page.items.length === 0 && !loading ? (
        <EmptyState title={t("gallery.empty")} hint={t("gallery.emptyHint")} />
      ) : !device ? (
        <EmptyState title={t("gallery.compareNeedsTwo")} />
      ) : (
        <MediaGrid
          items={page?.items ?? []}
          selection={selection}
          onToggle={onToggle}
          onOpen={onOpen}
          onLoadMore={loadMore}
          hasMore={Boolean(page && page.items.length < page.total)}
          loading={loading}
          t={t}
          height="calc(58vh - 210px)"
        />
      )}
      {loading && !page ? <Spinner label={t("common.loading")} /> : null}
    </Card>
  );
}
