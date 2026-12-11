import { useCallback, useEffect, useMemo, useState } from "react";
import { api, errorMessage } from "../api";
import type {
  Section,
  TransferProgress,
  TransferRecord,
  TransferSummary,
} from "../types";
import type { Translator } from "../i18n";
import {
  formatBytes,
  formatDate,
  formatDuration,
  transferLabel,
} from "../i18n";
import {
  IconPause,
  IconPlay,
  IconRefresh,
  IconStop,
  IconTransfer,
} from "../components/Icons";
import {
  Badge,
  Button,
  Card,
  EmptyState,
  ProgressBar,
  Spinner,
} from "../components/ui";

interface Props {
  t: Translator;
  live: Record<string, TransferProgress>;
  summary: TransferSummary | null;
  onSummary: (summary: TransferSummary) => void;
  onToast: (
    tone: "info" | "good" | "warn" | "error",
    title: string,
    text?: string,
  ) => void;
  onNavigate: (section: Section) => void;
}

type FilterMode = "all" | "active";

const ACTIVE = new Set([
  "queued",
  "preparing",
  "downloading",
  "uploading",
  "verifying",
  "paused",
  "needs_attention",
]);

export default function TransfersPage({
  t,
  live,
  summary,
  onSummary,
  onToast,
  onNavigate,
}: Props) {
  const [records, setRecords] = useState<TransferRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [filter, setFilter] = useState<FilterMode>("all");
  const [busy, setBusy] = useState<Record<string, boolean>>({});

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const listing = await api.listTransfers(300, 0);
      setRecords(listing.records);
      onSummary(listing.summary);
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [onSummary, onToast, t]);

  useEffect(() => {
    void load();
  }, [load]);

  // Refresh when a live transfer reaches a terminal state.
  const liveKey = useMemo(
    () =>
      Object.values(live)
        .map((progress) => `${progress.id}:${progress.status}`)
        .sort()
        .join("|"),
    [live],
  );

  useEffect(() => {
    if (!liveKey) return;
    const timer = window.setTimeout(() => {
      api
        .listTransfers(300, 0)
        .then((listing) => {
          setRecords(listing.records);
          onSummary(listing.summary);
        })
        .catch(() => {});
    }, 400);
    return () => window.clearTimeout(timer);
  }, [liveKey, onSummary]);

  const merged = useMemo(
    () =>
      records.map((record) => {
        const progress = live[record.id];
        return progress
          ? {
              ...record,
              status: progress.status,
              transferred: progress.transferred,
              size: progress.size || record.size,
              speed_bps: progress.speed_bps,
              error_message: progress.error_message ?? record.error_message,
              dest_name: progress.dest_name ?? record.dest_name,
              verified: progress.verified || record.verified,
            }
          : record;
      }),
    [records, live],
  );

  const visible = useMemo(
    () =>
      filter === "active"
        ? merged.filter((record) => ACTIVE.has(record.status))
        : merged,
    [merged, filter],
  );

  const act = async (
    record: TransferRecord,
    action: "pause" | "cancel" | "resume",
  ) => {
    setBusy((prev) => ({ ...prev, [record.id]: true }));
    try {
      if (action === "pause") await api.pauseTransfer(record.id);
      if (action === "cancel") await api.cancelTransfer(record.id);
      if (action === "resume") await api.resumeTransfer(record.id);
      await load();
    } catch (err) {
      onToast("error", t("error.transfer"), errorMessage(err));
    } finally {
      setBusy((prev) => ({ ...prev, [record.id]: false }));
    }
  };

  const resumeAll = async () => {
    try {
      const count = await api.resumeAllTransfers();
      onToast(count > 0 ? "good" : "info", t("transfers.resumeAll"), `${count}`);
      await load();
    } catch (err) {
      onToast("error", t("error.transfer"), errorMessage(err));
    }
  };

  return (
    <div className="page-inner">
      <Card>
        <div className="summary-strip">
          <div className="summary-cell">
            <div className="stat-value" style={{ fontSize: 22 }}>
              {summary?.active ?? 0}
            </div>
            <div className="stat-label">{t("transfers.active")}</div>
          </div>
          <div className="summary-cell">
            <div className="stat-value" style={{ fontSize: 22 }}>
              {summary?.queued ?? 0}
            </div>
            <div className="stat-label">{t("transfers.queued")}</div>
          </div>
          <div className="summary-cell">
            <div className="stat-value" style={{ fontSize: 22 }}>
              {summary?.completed ?? 0}
            </div>
            <div className="stat-label">{t("transfers.completed")}</div>
          </div>
          <div className="summary-cell">
            <div className="stat-value" style={{ fontSize: 22 }}>
              {summary?.failed ?? 0}
            </div>
            <div className="stat-label">{t("transfers.failed")}</div>
          </div>
          <div className="summary-cell">
            <div className="stat-value" style={{ fontSize: 22 }}>
              {summary && summary.speed_bps > 0
                ? `${formatBytes(summary.speed_bps)}/s`
                : "—"}
            </div>
            <div className="stat-label">{t("transfers.speedLabel")}</div>
          </div>
          <div className="summary-cell">
            <div className="stat-value" style={{ fontSize: 22 }}>
              {formatBytes(summary?.transferred_bytes ?? 0)}
            </div>
            <div className="stat-label">
              {formatBytes(summary?.total_bytes ?? 0)}
            </div>
          </div>
        </div>
        <div className="toolbar" style={{ marginTop: 14 }}>
          <div className="segmented">
            <button
              className={filter === "all" ? "active" : ""}
              onClick={() => setFilter("all")}
            >
              {t("transfers.filter.all")}
            </button>
            <button
              className={filter === "active" ? "active" : ""}
              onClick={() => setFilter("active")}
            >
              {t("transfers.filter.active")}
            </button>
          </div>
          <div className="spacer" />
          <Button
            size="sm"
            variant="ghost"
            icon={<IconPlay />}
            onClick={resumeAll}
          >
            {t("transfers.resumeAll")}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            icon={<IconRefresh />}
            loading={loading}
            onClick={() => load()}
          >
            {t("common.refresh")}
          </Button>
        </div>
      </Card>

      <Card>
        {loading && visible.length === 0 ? (
          <Spinner label={t("common.loading")} />
        ) : visible.length === 0 ? (
          <EmptyState
            icon={<IconTransfer />}
            title={t("transfers.empty")}
            hint={t("transfers.emptyHint")}
            action={
              <Button variant="primary" onClick={() => onNavigate("gallery")}>
                {t("nav.gallery")}
              </Button>
            }
          />
        ) : (
          visible.map((record) => {
            const percent =
              record.size > 0
                ? Math.min(100, (record.transferred / record.size) * 100)
                : 0;
            const eta =
              record.speed_bps > 0 && record.size > record.transferred
                ? (record.size - record.transferred) / record.speed_bps
                : null;
            const isActive = ACTIVE.has(record.status);
            return (
              <div key={record.id} className="transfer-row">
                <div className="transfer-main">
                  <div className="transfer-title">
                    <span className="clip" style={{ fontWeight: 600 }}>
                      {record.source_name}
                    </span>
                    <Badge
                      tone={
                        record.status === "completed"
                          ? "good"
                          : record.status === "failed"
                            ? "bad"
                            : record.status === "paused"
                              ? "warn"
                              : "info"
                      }
                    >
                      {transferLabel(t, record.status)}
                    </Badge>
                    {record.verified ? (
                      <Badge tone="good">{t("transfers.verified")}</Badge>
                    ) : record.status === "completed" ? (
                      <Badge tone="warn">{t("transfers.notVerified")}</Badge>
                    ) : null}
                  </div>
                  <div className="transfer-meta">
                    <span>
                      {t("transfers.from")}: {record.source_device_name}
                    </span>
                    <span>
                      {t("transfers.to")}: {record.dest_device_name}
                      {record.dest_name ? ` / ${record.dest_name}` : ""}
                    </span>
                    <span>{formatBytes(record.transferred)} / {formatBytes(record.size)}</span>
                    {record.speed_bps > 0 && isActive ? (
                      <span>{formatBytes(record.speed_bps)}/s</span>
                    ) : null}
                    {eta !== null && isActive ? (
                      <span>{t("transfers.eta", { value: formatDuration(eta) })}</span>
                    ) : null}
                    <span>{formatDate(record.created_at)}</span>
                    {record.attempts > 1 ? (
                      <span>{t("transfers.attempts", { n: record.attempts })}</span>
                    ) : null}
                  </div>
                  {record.error_message ? (
                    <div className="danger-box" style={{ padding: "6px 10px" }}>
                      {record.error_message}
                    </div>
                  ) : null}
                  {isActive ? (
                    <ProgressBar
                      value={percent}
                      tone={
                        record.status === "paused"
                          ? "warn"
                          : record.status === "needs_attention"
                            ? "bad"
                            : undefined
                      }
                    />
                  ) : null}
                </div>
                <div className="row gap-sm">
                  {["queued", "preparing", "downloading", "uploading", "verifying"].includes(
                    record.status,
                  ) ? (
                    <Button
                      size="sm"
                      variant="ghost"
                      icon={<IconPause />}
                      loading={busy[record.id]}
                      onClick={() => act(record, "pause")}
                      title={t("transfers.pause")}
                    />
                  ) : null}
                  {["paused", "failed", "needs_attention"].includes(record.status) ? (
                    <Button
                      size="sm"
                      variant="ghost"
                      icon={<IconPlay />}
                      loading={busy[record.id]}
                      onClick={() => act(record, "resume")}
                      title={t("transfers.resume")}
                    />
                  ) : null}
                  {isActive ? (
                    <Button
                      size="sm"
                      variant="ghost"
                      icon={<IconStop />}
                      loading={busy[record.id]}
                      onClick={() => act(record, "cancel")}
                      title={t("transfers.cancel")}
                    />
                  ) : null}
                </div>
              </div>
            );
          })
        )}
      </Card>
    </div>
  );
}
