import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, errorMessage } from "../api";
import type {
  ConflictPolicy,
  DeviceEntry,
  DeviceInfo,
  MediaDetail,
  MediaItem,
  Settings,
  StorageInfo,
  TransferItemInput,
  TransferPlan,
  TransferRequest,
} from "../types";
import type { Translator } from "../i18n";
import { formatBytes } from "../i18n";
import {
  IconChevron,
  IconFolder,
  IconRefresh,
  IconTransfer,
} from "../components/Icons";
import {
  Badge,
  Button,
  EmptyState,
  Field,
  Modal,
  ProgressBar,
  Spinner,
  Toggle,
} from "../components/ui";

interface Props {
  t: Translator;
  items: MediaItem[];
  devices: DeviceInfo[];
  settings: Settings | null;
  initialDestDeviceId?: string;
  onClose: () => void;
  onStarted: () => void;
  onToast: (
    tone: "info" | "good" | "warn" | "error",
    title: string,
    text?: string,
  ) => void;
}

interface Crumb {
  id: string;
  name: string;
}

export default function TransferDialog({
  t,
  items,
  devices,
  settings,
  initialDestDeviceId,
  onClose,
  onStarted,
  onToast,
}: Props) {
  const destinations = useMemo(
    () =>
      devices.filter(
        (device) =>
          device.capabilities.write &&
          device.kind !== "ios" &&
          device.status === "ready",
      ),
    [devices],
  );

  const firstSource = items[0]?.device_id ?? "";
  const [sourceDeviceId, setSourceDeviceId] = useState(firstSource);
  const sources = useMemo(() => {
    const ids = new Set(items.map((item) => item.device_id));
    return devices.filter((device) => ids.has(device.id));
  }, [devices, items]);

  const [destDeviceId, setDestDeviceId] = useState(
    () =>
      destinations.find((device) => device.id === initialDestDeviceId)?.id ??
      destinations[0]?.id ??
      "",
  );
  const [storages, setStorages] = useState<StorageInfo[]>([]);
  const [parent, setParent] = useState("");
  const [crumbs, setCrumbs] = useState<Crumb[]>([]);
  const [entries, setEntries] = useState<DeviceEntry[]>([]);
  const [loadingEntries, setLoadingEntries] = useState(false);
  const [newFolder, setNewFolder] = useState("");
  const [creating, setCreating] = useState(false);

  const [policy, setPolicy] = useState<ConflictPolicy>(
    settings?.conflict_policy ?? "keep_both",
  );
  const [verify, setVerify] = useState(settings?.verify_readback ?? true);
  const [includeCompanions, setIncludeCompanions] = useState(
    settings?.include_companions ?? true,
  );
  const [replaceConsent, setReplaceConsent] = useState(false);

  const [plan, setPlan] = useState<TransferPlan | null>(null);
  const [planning, setPlanning] = useState(false);
  const [planError, setPlanError] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);

  const [companionMap, setCompanionMap] = useState<Record<string, MediaItem[]>>(
    {},
  );

  const destDevice = destinations.find((device) => device.id === destDeviceId);
  const isFolderDest = destDevice?.kind === "folder";

  // Load companions up front so the plan counts them accurately.
  useEffect(() => {
    let cancelled = false;
    if (items.length === 0) return;
    (async () => {
      const next: Record<string, MediaItem[]> = {};
      for (const item of items.slice(0, 500)) {
        try {
          const detail = await api.mediaDetail(item.id);
          next[item.id] = (detail as MediaDetail).companions;
        } catch {
          next[item.id] = [];
        }
      }
      if (!cancelled) setCompanionMap(next);
    })();
    return () => {
      cancelled = true;
    };
  }, [items]);

  const toInput = useCallback(
    (item: MediaItem, withCompanions: boolean): TransferItemInput => ({
      object_id: item.object_id,
      name: item.name,
      size: item.size,
      media_type: item.media_type,
      taken_at: item.taken_at,
      companions: withCompanions
        ? (companionMap[item.id] ?? []).map((companion) => ({
            object_id: companion.object_id,
            name: companion.name,
            size: companion.size,
            media_type: companion.media_type,
            taken_at: companion.taken_at,
            companions: [],
          }))
        : [],
    }),
    [companionMap],
  );

  const itemInputs = useMemo(
    () => items.map((item) => toInput(item, includeCompanions)),
    [items, toInput, includeCompanions],
  );

  const loadEntries = useCallback(
    async (deviceId: string, folderId: string) => {
      setLoadingEntries(true);
      try {
        const list = await api.deviceEntries(deviceId, folderId);
        setEntries(list.filter((entry) => entry.is_folder));
      } catch (err) {
        setEntries([]);
        onToast("warn", t("transfer.destination"), errorMessage(err));
      } finally {
        setLoadingEntries(false);
      }
    },
    [onToast, t],
  );

  const selectStorage = useCallback(
    async (device: DeviceInfo, storage: StorageInfo | null) => {
      const startId = storage?.id ?? "";
      const startName = storage?.description ?? device.name;
      setParent(startId);
      setCrumbs([{ id: startId, name: startName }]);
      await loadEntries(device.id, startId);
    },
    [loadEntries],
  );

  // Prepare the destination browser whenever the device changes.
  useEffect(() => {
    let cancelled = false;
    setEntries([]);
    setStorages([]);
    setParent("");
    setCrumbs([]);
    if (!destDevice) return;
    (async () => {
      if (destDevice.kind === "folder") {
        if (cancelled) return;
        setParent("");
        setCrumbs([{ id: "", name: destDevice.name }]);
        const list = await api.deviceEntries(destDevice.id, "").catch(() => []);
        if (cancelled) return;
        setEntries(list.filter((entry) => entry.is_folder));
        return;
      }
      const storageList = await api.deviceStorages(destDevice.id).catch(() => []);
      if (cancelled) return;
      setStorages(storageList);
      if (storageList.length > 0) {
        const first = storageList[0];
        setParent(first.id);
        setCrumbs([{ id: first.id, name: first.description }]);
        const list = await api
          .deviceEntries(destDevice.id, first.id)
          .catch(() => []);
        if (cancelled) return;
        setEntries(list.filter((entry) => entry.is_folder));
      } else {
        setParent("");
        setCrumbs([{ id: "", name: destDevice.name }]);
        const list = await api.deviceEntries(destDevice.id, "").catch(() => []);
        if (cancelled) return;
        setEntries(list.filter((entry) => entry.is_folder));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [destDevice]);

  const openFolder = async (entry: DeviceEntry) => {
    if (!destDevice) return;
    setCrumbs((prev) => [...prev, { id: entry.object_id, name: entry.name }]);
    setParent(entry.object_id);
    await loadEntries(destDevice.id, entry.object_id);
  };

  const navigateCrumb = async (index: number) => {
    if (!destDevice) return;
    const crumb = crumbs[index];
    setCrumbs((prev) => prev.slice(0, index + 1));
    setParent(crumb.id);
    await loadEntries(destDevice.id, crumb.id);
  };

  const goUp = async () => {
    if (crumbs.length <= 1) return;
    await navigateCrumb(crumbs.length - 2);
  };

  const createFolder = async () => {
    if (!destDevice || !newFolder.trim()) return;
    setCreating(true);
    try {
      await api.createDeviceFolder(destDevice.id, parent, newFolder.trim());
      setNewFolder("");
      await loadEntries(destDevice.id, parent);
      onToast("good", t("devices.addFolder"), destDevice.name);
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    } finally {
      setCreating(false);
    }
  };

  const baseRequest = useMemo<Omit<TransferRequest, "replace_confirmed"> | null>(() => {
    if (!destDevice || items.length === 0) return null;
    if (!isFolderDest && !parent) return null;
    return {
      source_device_id: sourceDeviceId,
      dest_device_id: destDevice.id,
      dest_parent_id: parent || null,
      items: itemInputs,
      conflict_policy: policy,
      verify_readback: verify,
      include_companions: includeCompanions,
      label: null,
    };
  }, [
    destDevice,
    items.length,
    isFolderDest,
    parent,
    sourceDeviceId,
    itemInputs,
    policy,
    verify,
    includeCompanions,
  ]);

  // The preview shows what replacing would do, but the real start call only
  // carries the confirmation once the user explicitly checked the box.
  const planRequest = useMemo<TransferRequest | null>(
    () =>
      baseRequest
        ? {
            ...baseRequest,
            replace_confirmed: baseRequest.conflict_policy === "replace",
          }
        : null,
    [baseRequest],
  );

  const startRequest = useMemo<TransferRequest | null>(
    () =>
      baseRequest
        ? { ...baseRequest, replace_confirmed: replaceConsent }
        : null,
    [baseRequest, replaceConsent],
  );

  const planTicket = useRef(0);
  useEffect(() => {
    setReplaceConsent(false);
    if (!planRequest) {
      setPlan(null);
      setPlanError(null);
      return;
    }
    const ticket = ++planTicket.current;
    setPlanning(true);
    setPlanError(null);
    const timer = window.setTimeout(() => {
      api
        .planTransfer(planRequest)
        .then((value) => {
          if (planTicket.current === ticket) setPlan(value);
        })
        .catch((err) => {
          if (planTicket.current === ticket) {
            setPlan(null);
            setPlanError(errorMessage(err));
          }
        })
        .finally(() => {
          if (planTicket.current === ticket) setPlanning(false);
        });
    }, 280);
    return () => window.clearTimeout(timer);
  }, [planRequest]);

  const start = async () => {
    if (!startRequest) return;
    setStarting(true);
    try {
      await api.startTransfer(startRequest);
      onStarted();
    } catch (err) {
      onToast("error", t("error.transfer"), errorMessage(err));
    } finally {
      setStarting(false);
    }
  };

  const replaceNeedsConsent =
    policy === "replace" &&
    Boolean(plan?.items.some((item) => item.action === "replace"));

  const canStart =
    Boolean(startRequest) &&
    !planning &&
    !starting &&
    (!replaceNeedsConsent || replaceConsent) &&
    (plan ? plan.transfer_count > 0 : false);

  return (
    <Modal
      wide
      title={t("transfer.title")}
      subtitle={t("common.selected", { n: items.length })}
      onClose={onClose}
      footer={
        <>
          <span className="muted small" style={{ marginRight: "auto" }}>
            {plan
              ? t("transfer.planSummary", {
                  transfer: plan.transfer_count,
                  skip: plan.skip_count,
                  size: formatBytes(plan.total_bytes),
                })
              : planning
                ? t("common.loading")
                : ""}
          </span>
          <Button variant="ghost" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button
            variant="primary"
            icon={<IconTransfer />}
            disabled={!canStart}
            loading={starting}
            onClick={start}
          >
            {t("common.start")}
          </Button>
        </>
      }
    >
      <div className="grid" style={{ gridTemplateColumns: "1fr 1fr", gap: 18 }}>
        <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          {sources.length > 1 ? (
            <Field label={t("transfers.from")}>
              <select
                value={sourceDeviceId}
                onChange={(event) => setSourceDeviceId(event.target.value)}
              >
                {sources.map((device) => (
                  <option key={device.id} value={device.id}>
                    {device.name}
                  </option>
                ))}
              </select>
            </Field>
          ) : (
            <div className="small muted">
              {t("transfers.from")}: {sources[0]?.name ?? "—"}
            </div>
          )}

          <Field label={t("transfer.destination")}>
            <select
              value={destDeviceId}
              onChange={(event) => setDestDeviceId(event.target.value)}
            >
              {destinations.length === 0 ? (
                <option value="">{t("transfer.noDestination")}</option>
              ) : (
                destinations.map((device) => (
                  <option key={device.id} value={device.id}>
                    {device.name}
                  </option>
                ))
              )}
            </select>
          </Field>

          {destinations.length === 0 ? (
            <div className="warn-box">{t("transfer.noDestinationHint")}</div>
          ) : null}

          {destDevice ? (
            <div>
              <div className="row gap-sm wrap" style={{ marginBottom: 8 }}>
                {crumbs.map((crumb, index) => (
                  <span key={`${crumb.id}-${index}`} className="row gap-sm">
                    {index > 0 ? <IconChevron width={12} height={12} /> : null}
                    <button
                      className="btn btn-sm btn-ghost"
                      onClick={() => navigateCrumb(index)}
                    >
                      {crumb.name || destDevice.name}
                    </button>
                  </span>
                ))}
                <span className="spacer" />
                {crumbs.length > 1 ? (
                  <Button size="sm" variant="ghost" onClick={goUp}>
                    ↑
                  </Button>
                ) : null}
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<IconRefresh />}
                  onClick={() =>
                    loadEntries(destDevice.id, parent).catch(() => {})
                  }
                >
                  {t("common.refresh")}
                </Button>
              </div>

              {storages.length > 1 ? (
                <div className="row gap-sm" style={{ marginBottom: 8 }}>
                  {storages.map((storage) => (
                    <button
                      key={storage.id}
                      className={`btn btn-sm ${
                        parent === storage.id ? "btn-primary" : "btn-secondary"
                      }`}
                      onClick={() => selectStorage(destDevice, storage)}
                    >
                      {storage.description}
                    </button>
                  ))}
                </div>
              ) : null}

              <div
                style={{
                  border: "1px solid var(--border)",
                  borderRadius: 10,
                  maxHeight: 220,
                  overflowY: "auto",
                  padding: 4,
                }}
              >
                {loadingEntries ? (
                  <div style={{ padding: 10 }}>
                    <Spinner label={t("common.loading")} />
                  </div>
                ) : entries.length === 0 ? (
                  <div className="muted small" style={{ padding: 12 }}>
                    {t("common.none")}
                  </div>
                ) : (
                  entries.map((entry) => (
                    <button
                      key={entry.object_id}
                      className="nav-item"
                      style={{ width: "100%" }}
                      onClick={() => openFolder(entry)}
                    >
                      <IconFolder width={16} height={16} />
                      <span className="clip">{entry.name}</span>
                      <IconChevron
                        width={13}
                        height={13}
                        style={{ marginLeft: "auto" }}
                      />
                    </button>
                  ))
                )}
              </div>

              <div className="row gap-sm" style={{ marginTop: 8 }}>
                <input
                  type="text"
                  placeholder={t("devices.addFolder")}
                  value={newFolder}
                  onChange={(event) => setNewFolder(event.target.value)}
                  style={{ flex: 1 }}
                />
                <Button
                  size="sm"
                  icon={<IconFolder />}
                  loading={creating}
                  disabled={!newFolder.trim()}
                  onClick={createFolder}
                >
                  {t("common.start")}
                </Button>
              </div>

              {!isFolderDest && !parent ? (
                <div className="warn-box" style={{ marginTop: 8 }}>
                  {t("transfer.destination")}: {t("common.none")}
                </div>
              ) : null}
            </div>
          ) : null}
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <Field label={t("transfer.conflict")}>
            <select
              value={policy}
              onChange={(event) =>
                setPolicy(event.target.value as ConflictPolicy)
              }
            >
              <option value="skip">{t("transfer.conflict.skip")}</option>
              <option value="keep_both">{t("transfer.conflict.keep_both")}</option>
              <option value="replace">{t("transfer.conflict.replace")}</option>
            </select>
          </Field>

          <Toggle
            label={t("transfer.verify")}
            checked={verify}
            onChange={setVerify}
          />
          <Toggle
            label={t("transfer.companions")}
            checked={includeCompanions}
            onChange={setIncludeCompanions}
          />

          {replaceNeedsConsent ? (
            <label className="danger-box row gap-sm" style={{ alignItems: "flex-start" }}>
              <input
                type="checkbox"
                checked={replaceConsent}
                onChange={(event) => setReplaceConsent(event.target.checked)}
                style={{ marginTop: 2 }}
              />
              <span>{t("transfer.conflict.replace")}</span>
            </label>
          ) : null}

          <div>
            <div className="row gap-sm" style={{ marginBottom: 6 }}>
              <h3 className="small" style={{ fontWeight: 650 }}>
                {t("transfer.plan")}
              </h3>
              <div className="spacer" />
              {planning ? <Spinner /> : null}
              {plan ? (
                <>
                  <Badge tone="good">
                    {t("transfer.action.transfer")}: {plan.transfer_count}
                  </Badge>
                  <Badge tone="warn">
                    {t("transfer.skip")}: {plan.skip_count}
                  </Badge>
                </>
              ) : null}
            </div>
            {planError ? <div className="danger-box">{planError}</div> : null}
            {plan && plan.warnings.length > 0 ? (
              <div className="warn-box" style={{ marginBottom: 8 }}>
                <strong>{t("transfer.warnings")}</strong>
                <ul style={{ margin: "6px 0 0", paddingLeft: 18 }}>
                  {plan.warnings.map((warning, index) => (
                    <li key={index}>{warning}</li>
                  ))}
                </ul>
              </div>
            ) : null}
            <div
              style={{
                border: "1px solid var(--border)",
                borderRadius: 10,
                maxHeight: 230,
                overflowY: "auto",
              }}
            >
              {!plan ? (
                <EmptyState
                  title={t("transfer.plan")}
                  hint={destinations.length === 0 ? t("transfer.noDestinationHint") : undefined}
                />
              ) : plan.items.length === 0 ? (
                <div className="muted small" style={{ padding: 12 }}>
                  {t("common.none")}
                </div>
              ) : (
                plan.items.map((entry, index) => (
                  <div
                    key={`${entry.object_id}-${index}`}
                    className="transfer-row"
                    style={{ padding: "8px 12px" }}
                  >
                    <div className="transfer-main">
                      <div className="clip" style={{ fontWeight: 550 }}>
                        {entry.name}
                      </div>
                      {entry.reason ? (
                        <div className="muted tiny">{entry.reason}</div>
                      ) : null}
                    </div>
                    <span className="muted tiny nowrap">
                      {formatBytes(entry.size)}
                    </span>
                    <Badge
                      tone={
                        entry.action === "transfer"
                          ? "good"
                          : entry.action === "unsupported"
                            ? "bad"
                            : entry.action === "replace"
                              ? "warn"
                              : "neutral"
                      }
                    >
                      {t(`transfer.action.${entry.action}`)}
                    </Badge>
                  </div>
                ))
              )}
            </div>
            {plan && plan.skip_count > 0 ? (
              <div style={{ marginTop: 6 }}>
                <ProgressBar
                  value={plan.transfer_count}
                  max={plan.items.length || 1}
                />
              </div>
            ) : null}
          </div>
        </div>
      </div>
    </Modal>
  );
}
