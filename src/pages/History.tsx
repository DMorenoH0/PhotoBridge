import { useCallback, useEffect, useMemo, useState } from "react";
import { api, errorMessage } from "../api";
import type { TransferGroup, TransferRecord } from "../types";
import type { Translator } from "../i18n";
import {
  formatBytes,
  formatDate,
  transferLabel,
} from "../i18n";
import {
  IconChevron,
  IconHistory,
  IconRefresh,
} from "../components/Icons";
import {
  Badge,
  Button,
  Card,
  CardHeader,
  EmptyState,
  Spinner,
} from "../components/ui";

interface Props {
  t: Translator;
  onToast: (
    tone: "info" | "good" | "warn" | "error",
    title: string,
    text?: string,
  ) => void;
}

export default function HistoryPage({ t, onToast }: Props) {
  const [groups, setGroups] = useState<TransferGroup[]>([]);
  const [records, setRecords] = useState<TransferRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [pruneDays, setPruneDays] = useState(90);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [groupList, listing] = await Promise.all([
        api.listTransferGroups(100, 0),
        api.listTransfers(600, 0),
      ]);
      setGroups(groupList);
      setRecords(listing.records);
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [onToast, t]);

  useEffect(() => {
    void load();
  }, [load]);

  const byGroup = useMemo(() => {
    const map = new Map<string, TransferRecord[]>();
    for (const record of records) {
      const list = map.get(record.group_id);
      if (list) list.push(record);
      else map.set(record.group_id, [record]);
    }
    return map;
  }, [records]);

  const clear = async () => {
    if (!window.confirm(t("history.clearConfirm"))) return;
    setBusy(true);
    try {
      const removed = await api.clearHistory(true);
      onToast("good", t("history.clear"), t("settings.cleared", { n: removed }));
      await load();
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const prune = async () => {
    setBusy(true);
    try {
      const removed = await api.pruneHistory(pruneDays);
      onToast("good", t("history.prune", { days: pruneDays }), t("settings.cleared", { n: removed }));
      await load();
    } catch (err) {
      onToast("error", t("error.title"), errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="page-inner">
      <Card>
        <CardHeader
          title={t("history.groupLabel")}
          subtitle={t("history.subtitle")}
          right={
            <>
              <Button
                size="sm"
                variant="ghost"
                icon={<IconRefresh />}
                loading={loading}
                onClick={() => load()}
              >
                {t("common.refresh")}
              </Button>
              <Button
                size="sm"
                variant="danger"
                loading={busy}
                onClick={clear}
              >
                {t("history.clear")}
              </Button>
            </>
          }
        />
        <div className="row gap-sm wrap small">
          <label className="row gap-sm">
            <span className="muted">{t("settings.retainHistory")}</span>
            <input
              type="number"
              min={1}
              max={3650}
              value={pruneDays}
              onChange={(event) => setPruneDays(Number(event.target.value))}
              style={{ width: 92 }}
            />
          </label>
          <Button size="sm" variant="ghost" loading={busy} onClick={prune}>
            {t("settings.pruneNow")}
          </Button>
        </div>
      </Card>

      {loading && groups.length === 0 ? (
        <Card>
          <Spinner label={t("common.loading")} />
        </Card>
      ) : groups.length === 0 ? (
        <Card>
          <EmptyState icon={<IconHistory />} title={t("history.empty")} />
        </Card>
      ) : (
        <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          {groups.map((group) => {
            const items = byGroup.get(group.id) ?? [];
            const open = Boolean(expanded[group.id]);
            const total = Math.max(1, group.total_items);
            return (
              <Card key={group.id} className="group-row" style={{ padding: 14 }}>
                <div
                  className="group-head"
                  onClick={() =>
                    setExpanded((prev) => ({
                      ...prev,
                      [group.id]: !prev[group.id],
                    }))
                  }
                >
                  <IconChevron
                    width={16}
                    height={16}
                    style={{
                      transform: open ? "rotate(90deg)" : "none",
                      transition: "transform 0.12s ease",
                    }}
                  />
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div className="clip" style={{ fontWeight: 600 }}>
                      {group.source_device_name} → {group.dest_device_name}
                    </div>
                    <div className="muted tiny">
                      {formatDate(group.created_at)} · {formatBytes(group.total_bytes)}
                    </div>
                  </div>
                  <Badge tone="good">
                    {t("history.groupItems", {
                      done: group.completed_items,
                      total: group.total_items,
                      failed: group.failed_items,
                      skipped: group.skipped_items,
                    })}
                  </Badge>
                  <Badge tone={group.completed_items === group.total_items ? "good" : "info"}>
                    {Math.round((group.completed_items / total) * 100)}%
                  </Badge>
                </div>
                {open ? (
                  <div className="group-body">
                    {items.length === 0 ? (
                      <div className="muted small">{t("history.noItems")}</div>
                    ) : (
                      items.map((record) => (
                        <div key={record.id} className="transfer-row">
                          <div className="transfer-main">
                            <div className="transfer-title">
                              <span className="clip" style={{ fontWeight: 550 }}>
                                {record.dest_name ?? record.source_name}
                              </span>
                              <Badge
                                tone={
                                  record.status === "completed"
                                    ? "good"
                                    : record.status === "failed"
                                      ? "bad"
                                      : "neutral"
                                }
                              >
                                {transferLabel(t, record.status)}
                              </Badge>
                            </div>
                            <div className="transfer-meta">
                              <span>{formatBytes(record.size)}</span>
                              {record.dest_path ? (
                                <span className="mono clip" style={{ maxWidth: 420 }}>
                                  {record.dest_path}
                                </span>
                              ) : null}
                              {record.blake3_source ? (
                                <span className="mono">
                                  {record.blake3_source.slice(0, 16)}…
                                </span>
                              ) : null}
                              {record.verified ? (
                                <span>{t("transfers.verified")}</span>
                              ) : null}
                              {record.error_message ? (
                                <span style={{ color: "var(--bad)" }}>
                                  {record.error_message}
                                </span>
                              ) : null}
                            </div>
                          </div>
                          {record.dest_path ? (
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() =>
                                api.revealPath(record.dest_path!).catch((err) =>
                                  onToast("error", t("error.title"), errorMessage(err)),
                                )
                              }
                            >
                              {t("common.reveal")}
                            </Button>
                          ) : null}
                        </div>
                      ))
                    )}
                  </div>
                ) : null}
              </Card>
            );
          })}
        </div>
      )}
    </div>
  );
}
