import { useEffect, useState } from "react";
import { api } from "../api";
import type {
  AppInfo,
  DeviceInfo,
  LibraryFacets,
  Section,
  TransferRecord,
  TransferSummary,
} from "../types";
import type { Translator } from "../i18n";
import {
  formatBytes,
  formatDuration,
  kindLabel,
  statusLabel,
  transferLabel,
} from "../i18n";
import {
  IconChevron,
  IconFolder,
  IconImages,
  IconPhone,
  IconShield,
  IconTransfer,
} from "../components/Icons";
import { Badge, Button, Card, CardHeader, EmptyState, ProgressBar } from "../components/ui";

interface Props {
  t: Translator;
  devices: DeviceInfo[];
  info: AppInfo | null;
  summary: TransferSummary | null;
  onNavigate: (section: Section) => void;
  onRefresh: () => void;
  refreshing: boolean;
}

export default function HomePage({
  t,
  devices,
  info,
  summary,
  onNavigate,
  onRefresh,
  refreshing,
}: Props) {
  const [facets, setFacets] = useState<LibraryFacets | null>(null);
  const [recent, setRecent] = useState<TransferRecord[]>([]);

  useEffect(() => {
    api.mediaFacets(null).then(setFacets).catch(() => setFacets(null));
    api
      .listTransfers(5, 0)
      .then((listing) => setRecent(listing.records))
      .catch(() => setRecent([]));
  }, []);

  return (
    <div className="page-inner">
      <section className="hero">
        <div className="hero-text">
          <h1>{t("home.title")}</h1>
          <p>{t("home.subtitle")}</p>
          <div className="row gap-sm" style={{ marginTop: 18 }}>
            <Button
              variant="primary"
              icon={<IconImages />}
              onClick={() => onNavigate("gallery")}
            >
              {t("home.openGallery")}
            </Button>
            <Button icon={<IconPhone />} onClick={() => onNavigate("devices")}>
              {t("nav.devices")}
            </Button>
          </div>
        </div>
        <div className="hero-art">
          <IconTransfer width={58} height={58} />
        </div>
      </section>

      <div className="grid grid-4">
        <Card>
          <div className="stat">
            <span className="stat-value">{devices.length}</span>
            <span className="stat-label">{t("home.quickDevices")}</span>
          </div>
        </Card>
        <Card>
          <div className="stat">
            <span className="stat-value">{facets?.total ?? 0}</span>
            <span className="stat-label">{t("home.library")}</span>
          </div>
        </Card>
        <Card>
          <div className="stat">
            <span className="stat-value">{formatBytes(facets?.total_bytes ?? 0)}</span>
            <span className="stat-label">{t("home.libraryHint")}</span>
          </div>
        </Card>
        <Card>
          <div className="stat">
            <span className="stat-value">{summary ? summary.completed : 0}</span>
            <span className="stat-label">{t("home.transfers")}</span>
          </div>
        </Card>
      </div>

      <div className="grid grid-2">
        <Card>
          <CardHeader
            title={t("home.quickDevices")}
            right={
              <Button
                size="sm"
                variant="ghost"
                loading={refreshing}
                onClick={onRefresh}
              >
                {t("common.refresh")}
              </Button>
            }
          />
          {devices.length === 0 ? (
            <EmptyState
              icon={<IconPhone />}
              title={t("home.noDevices")}
              hint={t("home.noDevicesHint")}
              action={
                <Button variant="primary" onClick={() => onNavigate("devices")}>
                  {t("nav.devices")}
                </Button>
              }
            />
          ) : (
            <ul className="list-plain">
              {devices.map((device) => (
                <li key={device.id} className="row gap-sm">
                  <span className="device-icon" style={{ width: 32, height: 32 }}>
                    {device.kind === "folder" ? <IconFolder /> : <IconPhone />}
                  </span>
                  <div className="clip" style={{ flex: 1 }}>
                    <div className="clip" style={{ fontWeight: 600 }}>
                      {device.name}
                    </div>
                    <div className="muted tiny">
                      {kindLabel(t, device.kind)} · {statusLabel(t, device.status)}
                    </div>
                  </div>
                  <Badge tone={device.capabilities.write ? "good" : "neutral"}>
                    {device.capabilities.write
                      ? t("common.readWrite")
                      : t("common.readOnly")}
                  </Badge>
                </li>
              ))}
            </ul>
          )}
        </Card>

        <Card>
          <CardHeader
            title={t("home.recent")}
            right={
              <Button size="sm" variant="ghost" onClick={() => onNavigate("transfers")}>
                {t("nav.transfers")}
                <IconChevron width={14} height={14} />
              </Button>
            }
          />
          {recent.length === 0 ? (
            <EmptyState title={t("transfers.empty")} hint={t("transfers.emptyHint")} />
          ) : (
            <ul className="list-plain">
              {recent.map((record) => {
                const progress =
                  record.size > 0 ? (record.transferred / record.size) * 100 : 0;
                const terminal = ["completed", "skipped", "failed", "canceled"].includes(
                  record.status,
                );
                return (
                  <li key={record.id}>
                    <div className="row gap-sm">
                      <div className="clip" style={{ flex: 1 }}>
                        <div className="clip" style={{ fontWeight: 550 }}>
                          {record.source_name}
                        </div>
                        <div className="muted tiny">
                          {record.source_device_name} → {record.dest_device_name}
                        </div>
                      </div>
                      <Badge
                        tone={
                          record.status === "completed"
                            ? "good"
                            : record.status === "failed"
                              ? "bad"
                              : "info"
                        }
                      >
                        {transferLabel(t, record.status)}
                      </Badge>
                    </div>
                    {!terminal ? (
                      <div style={{ marginTop: 6 }}>
                        <ProgressBar value={progress} />
                      </div>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          )}
        </Card>
      </div>

      <Card>
        <CardHeader
          title={t("home.capabilities")}
          subtitle={t("home.hardwareNote")}
        />
        <div className="grid grid-3">
          <div>
            <div className="row gap-sm" style={{ marginBottom: 6 }}>
              <Badge tone="info">{kindLabel(t, "android")}</Badge>
            </div>
            <p className="small muted" style={{ lineHeight: 1.55 }}>
              {t("home.cap.android.read")}
            </p>
            <p className="small muted" style={{ lineHeight: 1.55, marginTop: 6 }}>
              {t("home.cap.android.write")}
            </p>
          </div>
          <div>
            <div className="row gap-sm" style={{ marginBottom: 6 }}>
              <Badge tone="warn">{kindLabel(t, "ios")}</Badge>
            </div>
            <p className="small muted" style={{ lineHeight: 1.55 }}>
              {t("home.cap.ios.read")}
            </p>
            <p className="small muted" style={{ lineHeight: 1.55, marginTop: 6 }}>
              {t("home.cap.ios.write")}
            </p>
          </div>
          <div>
            <div className="row gap-sm" style={{ marginBottom: 6 }}>
              <Badge tone="good">{kindLabel(t, "folder")}</Badge>
            </div>
            <p className="small muted" style={{ lineHeight: 1.55 }}>
              {t("home.cap.folder")}
            </p>
          </div>
        </div>
        {info && !info.hardware_verified ? (
          <div className="warn-box" style={{ marginTop: 14 }}>
            {t("settings.hardwareNotVerified")}
          </div>
        ) : null}
      </Card>

      <Card>
        <CardHeader
          title={t("home.howItWorks")}
          right={
            <span className="row gap-sm">
              <IconShield width={16} height={16} />
              <span className="muted tiny">{t("app.offline")}</span>
            </span>
          }
        />
        <ol className="note-list" style={{ fontSize: 13 }}>
          <li>{t("home.step1")}</li>
          <li>{t("home.step2")}</li>
          <li>{t("home.step3")}</li>
        </ol>
        {summary ? (
          <div className="summary-strip" style={{ marginTop: 14 }}>
            <div className="summary-cell">
              <div className="stat-value" style={{ fontSize: 20 }}>
                {summary.active}
              </div>
              <div className="stat-label">{t("transfers.active")}</div>
            </div>
            <div className="summary-cell">
              <div className="stat-value" style={{ fontSize: 20 }}>
                {summary.queued}
              </div>
              <div className="stat-label">{t("transfers.queued")}</div>
            </div>
            <div className="summary-cell">
              <div className="stat-value" style={{ fontSize: 20 }}>
                {summary.completed}
              </div>
              <div className="stat-label">{t("transfers.completed")}</div>
            </div>
            <div className="summary-cell">
              <div className="stat-value" style={{ fontSize: 20 }}>
                {summary.failed}
              </div>
              <div className="stat-label">{t("transfers.failed")}</div>
            </div>
            <div className="summary-cell">
              <div className="stat-value" style={{ fontSize: 20 }}>
                {summary.speed_bps > 0
                  ? `${formatBytes(summary.speed_bps)}/s`
                  : formatDuration(null)}
              </div>
              <div className="stat-label">{formatBytes(summary.transferred_bytes)}</div>
            </div>
          </div>
        ) : null}
      </Card>
    </div>
  );
}
