import { useState } from "react";
import { api, errorMessage } from "../api";
import type { AppInfo, DeviceInfo, ScanProgress } from "../types";
import type { Translator } from "../i18n";
import { formatBytes, formatDate, kindLabel, statusLabel } from "../i18n";
import {
  IconAlert,
  IconFolder,
  IconPause,
  IconPhone,
  IconRefresh,
  IconShield,
} from "../components/Icons";
import {
  Badge,
  Button,
  Card,
  CardHeader,
  EmptyState,
  ProgressBar,
  Spinner,
} from "../components/ui";

interface Props {
  t: Translator;
  devices: DeviceInfo[];
  info: AppInfo | null;
  scanning: Record<string, ScanProgress>;
  refreshing: boolean;
  onRefresh: () => void;
  onAddFolder: () => void;
  onToast: (tone: "info" | "good" | "warn" | "error", title: string, text?: string) => void;
  onDevicesChanged: (devices: DeviceInfo[]) => void;
}

export default function DevicesPage({
  t,
  devices,
  info,
  scanning,
  refreshing,
  onRefresh,
  onAddFolder,
  onToast,
  onDevicesChanged,
}: Props) {
  const [busy, setBusy] = useState<Record<string, boolean>>({});

  const scan = async (device: DeviceInfo) => {
    setBusy((prev) => ({ ...prev, [device.id]: true }));
    try {
      await api.scanDevice(device.id);
      onToast("info", t("devices.scanning"), device.name);
    } catch (err) {
      onToast("error", t("error.scan"), errorMessage(err));
    } finally {
      setBusy((prev) => ({ ...prev, [device.id]: false }));
    }
  };

  const stopScan = async (device: DeviceInfo) => {
    try {
      await api.cancelScan(device.id);
    } catch (err) {
      onToast("error", t("error.scan"), errorMessage(err));
    }
  };

  const refreshOne = async (device: DeviceInfo) => {
    setBusy((prev) => ({ ...prev, [device.id]: true }));
    try {
      await api.refreshDevice(device.id);
      const list = await api.listDevices();
      onDevicesChanged(list);
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    } finally {
      setBusy((prev) => ({ ...prev, [device.id]: false }));
    }
  };

  const forget = async (device: DeviceInfo) => {
    if (!window.confirm(`${t("devices.forget")}: ${device.name}?`)) return;
    try {
      await api.forgetFolder(device.id);
      const list = await api.listDevices();
      onDevicesChanged(list);
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    }
  };

  return (
    <div className="page-inner">
      <div className="toolbar">
        <Button
          icon={<IconRefresh />}
          loading={refreshing}
          onClick={onRefresh}
        >
          {t("devices.refreshAll")}
        </Button>
        <Button variant="ghost" icon={<IconFolder />} onClick={onAddFolder}>
          {t("devices.addFolder")}
        </Button>
        <div className="spacer" />
        <span className="muted small">{devices.length} · {t("common.items", { n: devices.length })}</span>
      </div>

      {devices.length === 0 ? (
        <Card>
          <EmptyState
            icon={<IconPhone />}
            title={t("devices.empty")}
            hint={t("devices.emptyHint")}
            action={
              <>
                <Button variant="primary" loading={refreshing} onClick={onRefresh}>
                  {t("devices.refreshAll")}
                </Button>
                <Button icon={<IconFolder />} onClick={onAddFolder}>
                  {t("devices.addFolder")}
                </Button>
              </>
            }
          />
        </Card>
      ) : (
        <div className="grid grid-2">
          {devices.map((device) => {
            const scanProgress = scanning[device.id];
            const isScanning = Boolean(scanProgress && !scanProgress.done);
            const canRead = device.status === "ready" && device.capabilities.read;
            const canWrite =
              device.status === "ready" && device.capabilities.write;
            return (
              <Card key={device.id}>
                <div className="device-card-head">
                  <div className="device-icon">
                    {device.kind === "folder" ? <IconFolder /> : <IconPhone />}
                  </div>
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div className="row gap-sm wrap">
                      <h2 className="clip">{device.name}</h2>
                      <Badge
                        tone={
                          device.status === "ready"
                            ? "good"
                            : device.status === "unauthorized"
                              ? "warn"
                              : "bad"
                        }
                      >
                        {statusLabel(t, device.status)}
                      </Badge>
                      <Badge tone={canWrite ? "info" : "neutral"}>
                        {canWrite ? t("common.readWrite") : t("common.readOnly")}
                      </Badge>
                    </div>
                    <div className="muted tiny" style={{ marginTop: 2 }}>
                      {kindLabel(t, device.kind)}
                      {device.manufacturer ? ` · ${device.manufacturer}` : ""}
                      {device.model ? ` · ${device.model}` : ""}
                    </div>
                  </div>
                </div>

                {device.status_message ? (
                  <div
                    className={
                      device.status === "ready" ? "hint-box" : "warn-box"
                    }
                    style={{ marginBottom: 12 }}
                  >
                    {device.status_message}
                  </div>
                ) : null}

                {device.storage.length > 0 ? (
                  <div style={{ marginBottom: 12 }}>
                    {device.storage.map((storage) => {
                      const capacity = storage.capacity_bytes ?? 0;
                      const free = storage.free_bytes ?? 0;
                      const used = capacity > 0 ? capacity - free : 0;
                      return (
                        <div key={storage.id} style={{ marginBottom: 8 }}>
                          <div className="row small">
                            <span className="clip">{storage.description}</span>
                            <span className="spacer" />
                            <span className="muted">
                              {capacity > 0
                                ? t("devices.free", { value: formatBytes(free) })
                                : "—"}
                            </span>
                          </div>
                          {capacity > 0 ? (
                            <div style={{ marginTop: 4 }}>
                              <ProgressBar value={used} max={capacity} />
                            </div>
                          ) : null}
                        </div>
                      );
                    })}
                  </div>
                ) : null}

                <div className="cap-grid">
                  <Cap label={t("devices.read")} on={device.capabilities.read} />
                  <Cap label={t("devices.write")} on={device.capabilities.write} />
                  <Cap label={t("devices.delete")} on={device.capabilities.delete} />
                  <Cap
                    label={t("devices.createFolders")}
                    on={device.capabilities.create_folders}
                  />
                  <Cap
                    label={t("devices.deviceThumbnails")}
                    on={device.capabilities.device_thumbnails}
                  />
                  <Cap
                    label={t("devices.photoLibrary")}
                    on={device.capabilities.write_photo_library}
                  />
                </div>

                {device.kind === "ios" ? (
                  <div className="hint-box" style={{ marginTop: 12 }}>
                    {t("devices.readOnlyIos")}
                  </div>
                ) : null}

                {scanProgress ? (
                  <div style={{ marginTop: 12 }}>
                    <div className="row small">
                      <span className="muted">
                        {scanProgress.done
                          ? t("devices.scanned", {
                              scanned: scanProgress.scanned,
                              found: scanProgress.media_found,
                            })
                          : `${scanProgress.phase} · ${scanProgress.scanned}`}
                      </span>
                      <span className="spacer" />
                      {scanProgress.current_path ? (
                        <span className="muted tiny clip" style={{ maxWidth: 220 }}>
                          {scanProgress.current_path}
                        </span>
                      ) : null}
                    </div>
                    <div style={{ marginTop: 4 }}>
                      <ProgressBar
                        value={scanProgress.done ? 100 : 55}
                        tone={scanProgress.error ? "bad" : isScanning ? "info" : "good"}
                      />
                    </div>
                    {scanProgress.error ? (
                      <div className="muted tiny" style={{ marginTop: 4 }}>
                        {scanProgress.error}
                      </div>
                    ) : null}
                  </div>
                ) : null}

                <div className="row gap-sm wrap" style={{ marginTop: 14 }}>
                  {isScanning ? (
                    <Button
                      variant="secondary"
                      icon={<IconPause />}
                      onClick={() => stopScan(device)}
                    >
                      {t("devices.stopScan")}
                    </Button>
                  ) : (
                    <Button
                      variant="primary"
                      icon={<IconShield />}
                      disabled={!canRead}
                      loading={busy[device.id]}
                      onClick={() => scan(device)}
                    >
                      {t("devices.scan")}
                    </Button>
                  )}
                  <Button
                    variant="ghost"
                    icon={<IconRefresh />}
                    onClick={() => refreshOne(device)}
                    loading={busy[device.id]}
                  >
                    {t("common.refresh")}
                  </Button>
                  {device.kind === "folder" ? (
                    <Button variant="danger" onClick={() => forget(device)}>
                      {t("devices.forget")}
                    </Button>
                  ) : null}
                  <div className="spacer" />
                  <span className="muted tiny">
                    {t("devices.lastSeen", { time: formatDate(device.last_seen) })}
                  </span>
                </div>
              </Card>
            );
          })}
        </div>
      )}

      <div className="grid grid-2">
        <Card>
          <CardHeader
            title={t("devices.iosRuntime")}
            right={
              <Badge tone={info?.ios.available ? "good" : "warn"}>
                {info?.ios.available
                  ? t("devices.iosInstalled")
                  : t("devices.iosMissing")}
              </Badge>
            }
          />
          <p className="small muted" style={{ lineHeight: 1.55 }}>
            {info?.ios.message ?? t("common.loading")}
          </p>
          <div className="kv">
            <span className="kv-label">{t("devices.status")}</span>
            <span className="kv-value">
              {info?.ios.device_count ?? 0} iPhone(s)
            </span>
          </div>
          {info?.ios.core_library ? (
            <div className="kv">
              <span className="kv-label">libimobiledevice</span>
              <span className="kv-value mono">{info.ios.core_library}</span>
            </div>
          ) : null}
          <details style={{ marginTop: 12 }}>
            <summary className="small" style={{ cursor: "pointer", fontWeight: 600 }}>
              {t("devices.iosHint")}
            </summary>
            <pre
              className="small muted"
              style={{ whiteSpace: "pre-wrap", marginTop: 8, lineHeight: 1.55 }}
            >
              {info?.ios.install_hint ?? ""}
            </pre>
          </details>
          <div className="hint-box" style={{ marginTop: 12 }}>
            {t("devices.connectIos")}
          </div>
        </Card>

        <Card>
          <CardHeader
            title={t("devices.wpd")}
            right={
              <Badge tone={info?.wpd_available ? "good" : "bad"}>
                {info?.wpd_available ? t("devices.wpdOk") : t("devices.wpdFail")}
              </Badge>
            }
          />
          <p className="small muted" style={{ lineHeight: 1.55 }}>
            {info?.wpd_message ?? t("common.loading")}
          </p>
          <div className="hint-box" style={{ marginTop: 12 }}>
            {t("devices.connectAndroid")}
          </div>
          <div className="warn-box" style={{ marginTop: 12 }}>
            <span className="row gap-sm">
              <IconAlert width={16} height={16} />
              <span>{t("devices.unsupportedHardware")}</span>
            </span>
          </div>
        </Card>
      </div>

      {refreshing ? <Spinner label={t("common.refreshing")} /> : null}
    </div>
  );
}

function Cap({ label, on }: { label: string; on: boolean }) {
  return (
    <div className="cap-item">
      <span className={`cap-dot ${on ? "on" : ""}`} />
      <span>
        {label}: {on ? "✓" : "—"}
      </span>
    </div>
  );
}
