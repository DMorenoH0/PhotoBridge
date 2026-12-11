import { useEffect, useState } from "react";
import { api, assetUrl, errorMessage } from "../api";
import type { MediaDetail, MediaItem } from "../types";
import type { Translator } from "../i18n";
import { formatBytes, formatDate, formatDuration } from "../i18n";
import {
  IconCheck,
  IconImages,
  IconMap,
  IconPlay,
  IconTransfer,
} from "../components/Icons";
import { Badge, Button, KeyValue, Modal, Spinner } from "../components/ui";

interface Props {
  t: Translator;
  item: MediaItem;
  onClose: () => void;
  onSend: () => void;
  onToast: (tone: "info" | "good" | "warn" | "error", title: string, text?: string) => void;
}

export default function Viewer({ t, item, onClose, onSend, onToast }: Props) {
  const [detail, setDetail] = useState<MediaDetail | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setDetail(null);
    setPreview(null);
    setPreviewError(null);
    api
      .mediaDetail(item.id)
      .then((value) => {
        if (!cancelled) setDetail(value);
      })
      .catch((err) => {
        if (!cancelled) setPreviewError(errorMessage(err));
      });
    api
      .preparePreview(item.device_id, item.object_id, item.name)
      .then((path) => {
        if (!cancelled) setPreview(assetUrl(path));
      })
      .catch((err) => {
        if (!cancelled) setPreviewError(errorMessage(err));
      });
    return () => {
      cancelled = true;
    };
  }, [item.id, item.device_id, item.object_id, item.name]);

  const exifEntries = detail?.exif
    ? Object.entries(detail.exif).filter(([, value]) => value !== null && value !== undefined)
    : [];

  const copy = async (value: string) => {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      onToast("warn", t("viewer.copy"), value);
    }
  };

  return (
    <Modal
      wide
      title={item.name}
      subtitle={
        <span className="row gap-sm">
          <Badge tone="info">{item.media_type}</Badge>
          {item.companion_of ? <Badge>{t("viewer.companions")}</Badge> : null}
        </span>
      }
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("common.close")}
          </Button>
          <Button variant="primary" icon={<IconTransfer />} onClick={onSend}>
            {t("gallery.send")}
          </Button>
        </>
      }
    >
      <div className="viewer">
        <div className="viewer-stage">
          {previewError ? (
            <div className="stage-note">
              <IconImages width={40} height={40} />
              <p style={{ marginTop: 10 }}>{t("error.preview")}</p>
              <p style={{ marginTop: 6, fontSize: 12 }}>{previewError}</p>
            </div>
          ) : !preview ? (
            <div className="stage-note">
              <Spinner label={t("gallery.fetchPreview")} />
            </div>
          ) : item.media_type === "video" ? (
            <video src={preview} controls autoPlay={false} preload="metadata" />
          ) : (
            <img src={preview} alt={item.name} />
          )}
        </div>

        <div className="viewer-info">
          <div>
            <h3>{t("viewer.info")}</h3>
            <KeyValue label={t("viewer.captureDate")}>{formatDate(item.taken_at)}</KeyValue>
            <KeyValue label={t("viewer.created")}>{formatDate(item.created_at)}</KeyValue>
            <KeyValue label={t("viewer.modified")}>{formatDate(item.modified_at)}</KeyValue>
            <KeyValue label={t("viewer.size")}>{formatBytes(item.size)}</KeyValue>
            <KeyValue label={t("viewer.dimensions")}>
              {item.width && item.height ? `${item.width} × ${item.height}` : "—"}
            </KeyValue>
            <KeyValue label={t("viewer.duration")}>
              {item.duration_ms ? formatDuration(item.duration_ms / 1000) : "—"}
            </KeyValue>
            <KeyValue label={t("viewer.camera")}>{item.camera ?? "—"}</KeyValue>
            <KeyValue label={t("viewer.lens")}>{item.lens ?? "—"}</KeyValue>
            <KeyValue label={t("viewer.path")} mono>
              {item.path ?? item.object_id}
            </KeyValue>
            <KeyValue label={t("viewer.device")} mono>
              {item.device_id}
            </KeyValue>
          </div>

          {item.gps_lat !== null && item.gps_lon !== null ? (
            <div>
              <h3>{t("viewer.gps")}</h3>
              <div className="row gap-sm wrap">
                <span className="mono">
                  {item.gps_lat.toFixed(6)}, {item.gps_lon.toFixed(6)}
                </span>
                <a
                  className="btn btn-sm btn-secondary"
                  href={`https://www.openstreetmap.org/?mlat=${item.gps_lat}&mlon=${item.gps_lon}#map=15/${item.gps_lat}/${item.gps_lon}`}
                  target="_blank"
                  rel="noreferrer"
                >
                  <IconMap width={14} height={14} />
                  {t("viewer.map")}
                </a>
              </div>
            </div>
          ) : null}

          <div>
            <h3>{t("viewer.metadata")}</h3>
            {exifEntries.length === 0 ? (
              <p className="muted small">{t("viewer.noExif")}</p>
            ) : (
              exifEntries.map(([key, value]) => (
                <KeyValue key={key} label={key}>
                  {String(value)}
                </KeyValue>
              ))
            )}
          </div>

          {item.hash ? (
            <div>
              <h3>{t("viewer.hash")}</h3>
              <div className="row gap-sm">
                <span className="mono" style={{ flex: 1 }}>
                  {item.hash}
                </span>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={copied ? <IconCheck width={14} height={14} /> : undefined}
                  onClick={() => copy(item.hash ?? "")}
                >
                  {copied ? t("viewer.copied") : t("viewer.copy")}
                </Button>
              </div>
            </div>
          ) : null}

          {detail && detail.companions.length > 0 ? (
            <div>
              <h3>{t("viewer.companions")}</h3>
              <ul className="list-plain">
                {detail.companions.map((companion) => (
                  <li key={companion.id} className="row gap-sm">
                    <IconPlay width={14} height={14} />
                    <span className="clip" style={{ flex: 1 }}>
                      {companion.name}
                    </span>
                    <span className="muted tiny">{formatBytes(companion.size)}</span>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}

          {detail && detail.duplicates.length > 0 ? (
            <div>
              <h3>{t("viewer.duplicates")}</h3>
              <ul className="list-plain">
                {detail.duplicates.map((duplicate) => (
                  <li key={duplicate.id}>
                    <div className="clip">{duplicate.name}</div>
                    <div className="muted tiny info mono">{duplicate.device_id}</div>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}

          {detail && detail.notes.length > 0 ? (
            <div>
              <h3>{t("viewer.notes")}</h3>
              <ul className="note-list">
                {detail.notes.map((note, index) => (
                  <li key={index}>{note}</li>
                ))}
              </ul>
            </div>
          ) : null}

          <div className="hint-box">{t("app.offline")}</div>
        </div>
      </div>
    </Modal>
  );
}
