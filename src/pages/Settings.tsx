import { useEffect, useState } from "react";
import { api, errorMessage } from "../api";
import type {
  AppInfo,
  CacheStats,
  DeviceInfo,
  Settings,
} from "../types";
import type { Translator } from "../i18n";
import { formatBytes } from "../i18n";
import {
  IconRefresh,
  IconShield,
} from "../components/Icons";
import {
  Badge,
  Button,
  Card,
  CardHeader,
  Field,
  KeyValue,
  Spinner,
  Toggle,
} from "../components/ui";

interface Props {
  t: Translator;
  info: AppInfo | null;
  settings: Settings | null;
  settingsBusy: boolean;
  onChange: (patch: Partial<Settings>) => void;
  onToast: (
    tone: "info" | "good" | "warn" | "error",
    title: string,
    text?: string,
  ) => void;
  onInfo: (info: AppInfo) => void;
}

const DEFAULTS: Settings = {
  theme: "system",
  language: "en",
  max_parallel_transfers: 2,
  verify_readback: true,
  conflict_policy: "keep_both",
  include_companions: true,
  thumbnail_cache_mb: 1024,
  staging_dir: null,
  device_poll_seconds: 4,
  retain_history_days: 90,
  open_folder_after_transfer: false,
  reduce_motion: false,
  last_source_device_id: null,
  last_dest_device_id: null,
};

export default function SettingsPage({
  t,
  info,
  settings,
  settingsBusy,
  onChange,
  onToast,
  onInfo,
}: Props) {
  const [stats, setStats] = useState<CacheStats | null>(null);
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [compareA, setCompareA] = useState("");
  const [compareB, setCompareB] = useState("");
  const [compareBusy, setCompareBusy] = useState(false);
  const [compareText, setCompareText] = useState<string | null>(null);
  const [duplicates, setDuplicates] = useState<string | null>(null);

  const loadStats = () =>
    api
      .storageStats()
      .then(setStats)
      .catch(() => setStats(null));

  useEffect(() => {
    void loadStats();
    api
      .listDevices()
      .then(setDevices)
      .catch(() => setDevices([]));
  }, []);

  if (!settings) {
    return (
      <div className="page-inner">
        <Spinner label={t("common.loading")} />
      </div>
    );
  }

  const clear = async (kind: "thumbs" | "previews" | "staging") => {
    setBusy(kind);
    try {
      const removed =
        kind === "thumbs"
          ? await api.clearThumbnailCache()
          : kind === "previews"
            ? await api.clearPreviews()
            : await api.clearStaging();
      onToast("good", t("common.done"), t("settings.cleared", { n: removed }));
      await loadStats();
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    } finally {
      setBusy(null);
    }
  };

  const reset = async () => {
    if (!window.confirm(t("settings.reset"))) return;
    onChange(DEFAULTS);
  };

  const refreshInfo = async () => {
    try {
      const fresh = await api.appInfo();
      onInfo(fresh);
      onToast("good", t("common.refresh"), t("settings.iosStatus"));
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    }
  };

  const compare = async () => {
    if (!compareA || !compareB || compareA === compareB) return;
    setCompareBusy(true);
    setCompareText(null);
    try {
      const report = await api.compareDevices(compareA, compareB);
      setCompareText(
        [
          `${report.name_a} vs ${report.name_b}`,
          `${report.count_a} / ${report.count_b} · ${formatBytes(report.bytes_a)} / ${formatBytes(report.bytes_b)}`,
          `shared: ${report.shared_hashes} · only A: ${report.only_a} · only B: ${report.only_b}`,
          report.note,
        ].join("\n"),
      );
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    } finally {
      setCompareBusy(false);
    }
  };

  const duplicatesReport = async () => {
    try {
      const report = await api.duplicateReport(null);
      setDuplicates(
        `${report.duplicate_items} · ${formatBytes(report.wasted_bytes)}`,
      );
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    }
  };

  return (
    <div className="page-inner">
      <Card>
        <CardHeader title={t("settings.appearance")} />
        <div className="settings-section">
          <Field label={t("settings.theme")}>
            <div className="segmented">
              {(["system", "light", "dark"] as const).map((theme) => (
                <button
                  key={theme}
                  className={settings.theme === theme ? "active" : ""}
                  onClick={() => onChange({ theme })}
                >
                  {t(`settings.theme.${theme}`)}
                </button>
              ))}
            </div>
          </Field>
          <Field label={t("settings.language")}>
            <div className="segmented">
              {(["en", "es"] as const).map((language) => (
                <button
                  key={language}
                  className={settings.language === language ? "active" : ""}
                  onClick={() => onChange({ language })}
                >
                  {language === "en" ? "English" : "Español"}
                </button>
              ))}
            </div>
          </Field>
          <Toggle
            label={t("settings.reduceMotion")}
            checked={settings.reduce_motion}
            onChange={(value) => onChange({ reduce_motion: value })}
          />
        </div>
      </Card>

      <Card>
        <CardHeader title={t("settings.behavior")} subtitle={t("settings.concurrencyHint")} />
        <div className="settings-section">
          <Field label={t("settings.concurrency")}>
            <input
              type="number"
              min={1}
              max={4}
              value={settings.max_parallel_transfers}
              onChange={(event) =>
                onChange({
                  max_parallel_transfers: Math.max(
                    1,
                    Math.min(4, Number(event.target.value) || 1),
                  ),
                })
              }
              style={{ width: 110 }}
            />
          </Field>
          <Field label={t("settings.conflict")}>
            <select
              value={settings.conflict_policy}
              onChange={(event) =>
                onChange({
                  conflict_policy: event.target
                    .value as Settings["conflict_policy"],
                })
              }
            >
              <option value="skip">{t("transfer.conflict.skip")}</option>
              <option value="keep_both">{t("transfer.conflict.keep_both")}</option>
              <option value="replace">{t("transfer.conflict.replace")}</option>
            </select>
          </Field>
          <Toggle
            label={t("settings.verify")}
            checked={settings.verify_readback}
            onChange={(value) => onChange({ verify_readback: value })}
          />
          <Toggle
            label={t("settings.companions")}
            checked={settings.include_companions}
            onChange={(value) => onChange({ include_companions: value })}
          />
          <Toggle
            label={t("settings.openFolder")}
            checked={settings.open_folder_after_transfer}
            onChange={(value) => onChange({ open_folder_after_transfer: value })}
          />
          <Field label={t("settings.retainHistory")}>
            <input
              type="number"
              min={1}
              max={3650}
              value={settings.retain_history_days}
              onChange={(event) =>
                onChange({
                  retain_history_days: Math.max(
                    1,
                    Number(event.target.value) || 1,
                  ),
                })
              }
              style={{ width: 110 }}
            />
          </Field>
          <Field label={t("settings.poll")}>
            <input
              type="number"
              min={2}
              max={60}
              value={settings.device_poll_seconds}
              onChange={(event) =>
                onChange({
                  device_poll_seconds: Math.max(
                    2,
                    Math.min(60, Number(event.target.value) || 4),
                  ),
                })
              }
              style={{ width: 110 }}
            />
          </Field>
        </div>
      </Card>

      <Card>
        <CardHeader
          title={t("settings.storage")}
          subtitle={
            stats
              ? t("settings.cacheStats", {
                  thumb: formatBytes(stats.thumbnails_bytes),
                  staging: formatBytes(stats.staging_bytes),
                })
              : undefined
          }
          right={
            <Button size="sm" variant="ghost" icon={<IconRefresh />} onClick={loadStats}>
              {t("common.refresh")}
            </Button>
          }
        />
        <div className="row gap-sm wrap">
          <Button
            size="sm"
            variant="secondary"
            loading={busy === "thumbs"}
            onClick={() => clear("thumbs")}
          >
            {t("settings.clearThumbs")}
          </Button>
          <Button
            size="sm"
            variant="secondary"
            loading={busy === "previews"}
            onClick={() => clear("previews")}
          >
            {t("settings.clearPreviews")}
          </Button>
          <Button
            size="sm"
            variant="secondary"
            loading={busy === "staging"}
            onClick={() => clear("staging")}
          >
            {t("settings.clearStaging")}
          </Button>
        </div>
        {stats ? (
          <div style={{ marginTop: 12 }}>
            <KeyValue label={t("settings.storage")}>
              {formatBytes(stats.thumbnails_bytes)} · {stats.thumbnails_files}{" "}
              {t("common.files", { n: stats.thumbnails_files })}
            </KeyValue>
            <KeyValue label={t("settings.clearStaging")}>
              {formatBytes(stats.staging_bytes)} · {stats.staging_files}
            </KeyValue>
          </div>
        ) : null}
      </Card>

      <Card>
        <CardHeader title={t("devices.title")} />
        <div className="row gap-sm wrap">
          <select value={compareA} onChange={(event) => setCompareA(event.target.value)}>
            <option value="">{t("common.none")}</option>
            {devices.map((device) => (
              <option key={device.id} value={device.id}>
                {device.name}
              </option>
            ))}
          </select>
          <select value={compareB} onChange={(event) => setCompareB(event.target.value)}>
            <option value="">{t("common.none")}</option>
            {devices.map((device) => (
              <option key={device.id} value={device.id}>
                {device.name}
              </option>
            ))}
          </select>
          <Button
            size="sm"
            loading={compareBusy}
            disabled={!compareA || !compareB || compareA === compareB}
            onClick={compare}
          >
            {t("settings.compare")}
          </Button>
          <Button size="sm" variant="ghost" onClick={duplicatesReport}>
            {t("settings.duplicates")}
          </Button>
        </div>
        {compareText ? (
          <pre className="small muted" style={{ whiteSpace: "pre-wrap", marginTop: 10 }}>
            {compareText}
          </pre>
        ) : null}
        {duplicates ? (
          <div className="hint-box" style={{ marginTop: 10 }}>
            {duplicates}
          </div>
        ) : null}
      </Card>

      <Card>
        <CardHeader title={t("settings.paths")} />
        {[
          { label: t("settings.database"), path: info?.database_path },
          { label: t("settings.clearStaging"), path: info?.staging_path },
          { label: t("settings.clearThumbs"), path: info?.thumbnails_path },
          { label: t("devices.status"), path: info?.logs_path },
        ].map((row) =>
          row.path ? (
            <div key={row.label} className="path-row">
              <span className="muted">{row.label}</span>
              <span className="mono clip">{row.path}</span>
              <Button
                size="sm"
                variant="ghost"
                onClick={() =>
                  api.revealPath(row.path!).catch((err) =>
                    onToast("error", t("error.title"), errorMessage(err)),
                  )
                }
              >
                {t("common.open")}
              </Button>
            </div>
          ) : null,
        )}
      </Card>

      <Card>
        <CardHeader
          title={t("settings.about")}
          right={
            <Button size="sm" variant="ghost" icon={<IconRefresh />} onClick={refreshInfo}>
              {t("common.refresh")}
            </Button>
          }
        />
        <KeyValue label={t("settings.version", { version: "" })}>
          {info ? `v${info.version}` : "—"}
        </KeyValue>
        <KeyValue label={t("settings.platform")}>{info?.platform ?? "—"}</KeyValue>
        <KeyValue label={t("settings.iosStatus")}>
          <Badge tone={info?.ios.available ? "good" : "warn"}>
            {info?.ios.available
              ? t("devices.iosInstalled")
              : t("devices.iosMissing")}
          </Badge>
        </KeyValue>
        <KeyValue label={t("settings.wpdStatus")}>
          <Badge tone={info?.wpd_available ? "good" : "bad"}>
            {info?.wpd_available ? t("devices.wpdOk") : t("devices.wpdFail")}
          </Badge>
        </KeyValue>
        {info && !info.hardware_verified ? (
          <div className="warn-box" style={{ marginTop: 10 }}>
            {t("settings.hardwareNotVerified")}
          </div>
        ) : null}
        <div className="row gap-sm wrap" style={{ marginTop: 12 }}>
          <Button variant="secondary" loading={settingsBusy} onClick={reset}>
            {t("settings.reset")}
          </Button>
          <span className="row gap-sm muted tiny">
            <IconShield width={14} height={14} />
            {t("app.offline")}
          </span>
        </div>
      </Card>
    </div>
  );
}
