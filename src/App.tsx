import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { api, errorMessage } from "./api";
import { makeTranslator } from "./i18n";
import type {
  AppInfo,
  DeviceInfo,
  Section,
  Settings,
  ScanProgress,
  TransferProgress,
  TransferSummary,
} from "./types";
import {
  IconClose,
  IconFolder,
  IconImages,
  IconHome,
  IconPhone,
  IconSettings,
  IconTransfer,
  IconHistory,
} from "./components/Icons";
import { Button } from "./components/ui";
import HomePage from "./pages/Home";
import DevicesPage from "./pages/Devices";
import GalleryPage from "./pages/Gallery";
import TransfersPage from "./pages/Transfers";
import HistoryPage from "./pages/History";
import SettingsPage from "./pages/Settings";

type ToastTone = "info" | "good" | "warn" | "error";
interface Toast {
  id: number;
  tone: ToastTone;
  title: string;
  text?: string;
}

const NAV: { id: Section; icon: typeof IconHome }[] = [
  { id: "home", icon: IconHome },
  { id: "devices", icon: IconPhone },
  { id: "gallery", icon: IconImages },
  { id: "transfers", icon: IconTransfer },
  { id: "history", icon: IconHistory },
  { id: "settings", icon: IconSettings },
];

export default function App() {
  const [section, setSection] = useState<Section>("home");
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [summary, setSummary] = useState<TransferSummary | null>(null);
  const [live, setLive] = useState<Record<string, TransferProgress>>({});
  const [scanning, setScanning] = useState<Record<string, ScanProgress>>({});
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [refreshing, setRefreshing] = useState(false);
  const toastId = useRef(1);
  const t = useMemo(
    () => makeTranslator(settings?.language ?? "en"),
    [settings?.language],
  );

  const pushToast = useCallback((tone: ToastTone, title: string, text?: string) => {
    const id = toastId.current++;
    setToasts((prev) => [...prev.slice(-3), { id, tone, title, text }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((toast) => toast.id !== id));
    }, tone === "error" ? 9000 : 5000);
  }, []);

  const refreshDevices = useCallback(async () => {
    setRefreshing(true);
    try {
      const list = await api.refreshDevices();
      setDevices(list);
    } catch (err) {
      pushToast("error", t("error.title"), errorMessage(err));
    } finally {
      setRefreshing(false);
    }
  }, [pushToast, t]);

  // Initial load.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const [loadedInfo, loadedSettings, loadedDevices, listing] =
          await Promise.all([
            api.appInfo(),
            api.getSettings(),
            api.listDevices(),
            api.listTransfers(200, 0),
          ]);
        if (cancelled) return;
        setInfo(loadedInfo);
        setSettings(loadedSettings);
        setDevices(loadedDevices);
        setSummary(listing.summary);
      } catch (err) {
        if (!cancelled) pushToast("error", t("error.title"), errorMessage(err));
      }
      try {
        const list = await api.refreshDevices();
        if (!cancelled) setDevices(list);
      } catch {
        // Discovery errors are shown in the Devices page via status messages.
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [pushToast, t]);

  // Realtime events from Rust.
  useEffect(() => {
    const unlisten: Array<() => void> = [];
    (async () => {
      unlisten.push(
        await listen<DeviceInfo[]>("devices-changed", (event) => {
          setDevices(event.payload);
        }),
      );
      unlisten.push(
        await listen<ScanProgress>("scan-progress", (event) => {
          const progress = event.payload;
          setScanning((prev) => ({ ...prev, [progress.device_id]: progress }));
          if (progress.done) {
            if (progress.error) {
              pushToast("error", t("error.scan"), progress.error);
            } else if (!progress.canceled) {
              pushToast(
                "good",
                t("devices.scan"),
                t("devices.scanned", {
                  scanned: progress.scanned,
                  found: progress.media_found,
                }),
              );
            }
          }
        }),
      );
      unlisten.push(
        await listen<TransferProgress>("transfer-progress", (event) => {
          const progress = event.payload;
          setLive((prev) => ({ ...prev, [progress.id]: progress }));
          if (
            progress.status === "completed" ||
            progress.status === "failed" ||
            progress.status === "needs_attention"
          ) {
            api.transferSummary().then(setSummary).catch(() => {});
            if (progress.status === "failed") {
              pushToast(
                "error",
                t("error.transfer"),
                progress.error_message ?? progress.dest_name ?? progress.id,
              );
            }
          }
        }),
      );
      unlisten.push(
        await listen<TransferGroupLike>("transfer-started", () => {
          api.transferSummary().then(setSummary).catch(() => {});
        }),
      );
    })();
    return () => {
      unlisten.forEach((fn) => fn());
    };
  }, [pushToast, t]);

  // Theme handling (system follows the OS through CSS media queries).
  useEffect(() => {
    if (!settings) return;
    const root = document.documentElement;
    if (settings.theme === "system") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", settings.theme);
    }
    document.documentElement.style.setProperty(
      "--reduce-motion",
      settings.reduce_motion ? "1" : "0",
    );
  }, [settings]);

  // Keyboard: Escape closes nothing global yet; Ctrl+R refreshes devices.
  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "r") {
        event.preventDefault();
        void refreshDevices();
      }
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [refreshDevices]);

  const updateSettings = useCallback(
    async (patch: Partial<Settings>) => {
      if (!settings) return;
      const next = { ...settings, ...patch };
      setSettings(next);
      try {
        const saved = await api.saveSettings(next);
        setSettings(saved);
      } catch (err) {
        pushToast("error", t("error.title"), errorMessage(err));
      }
    },
    [settings, pushToast, t],
  );

  const addFolder = useCallback(async () => {
    try {
      const picked = await openDialog({
        directory: true,
        multiple: false,
        title: t("devices.addFolder"),
      });
      if (typeof picked !== "string") return;
      await api.registerFolder(picked);
      const list = await api.listDevices();
      setDevices(list);
      pushToast("good", t("devices.addFolder"), picked);
    } catch (err) {
      pushToast("error", t("error.title"), errorMessage(err));
    }
  }, [pushToast, t]);

  const sectionTitle = t(`nav.${section}`);
  const subtitleBySection: Record<Section, string> = {
    home: t("app.tagline"),
    devices: t("devices.subtitle"),
    gallery: t("gallery.subtitle"),
    transfers: t("transfers.subtitle"),
    history: t("history.subtitle"),
    settings: t("settings.title"),
  };

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark">PB</div>
          <div>
            <div className="brand-name">PhotoBridge</div>
            <div className="brand-tagline">{t("app.tagline")}</div>
          </div>
        </div>
        <nav>
          {NAV.map(({ id, icon: Icon }) => (
            <button
              key={id}
              className={`nav-item ${section === id ? "active" : ""}`}
              onClick={() => setSection(id)}
            >
              <Icon />
              <span>{t(`nav.${id}`)}</span>
              {id === "transfers" && summary && summary.active + summary.queued > 0 ? (
                <span className="nav-count">{summary.active + summary.queued}</span>
              ) : null}
            </button>
          ))}
        </nav>
        <div className="sidebar-footer">
          <div>{t("app.offline")}</div>
          <div>v{info?.version ?? "0.1.0"}</div>
        </div>
      </aside>

      <main className="main">
        <header className="topbar">
          <div>
            <h1>{sectionTitle}</h1>
            <p className="topbar-sub">{subtitleBySection[section]}</p>
          </div>
          <div className="topbar-actions">
            {section === "devices" ? (
              <Button icon={<IconFolder />} onClick={addFolder}>
                {t("devices.addFolder")}
              </Button>
            ) : null}
            <Button
              icon={<IconSettings />}
              variant="ghost"
              onClick={() => setSection("settings")}
              aria-label={t("nav.settings")}
            />
          </div>
        </header>

        <div className="page">
          {section === "home" ? (
            <HomePage
              t={t}
              devices={devices}
              info={info}
              summary={summary}
              onNavigate={setSection}
              onRefresh={refreshDevices}
              refreshing={refreshing}
            />
          ) : section === "devices" ? (
            <DevicesPage
              t={t}
              devices={devices}
              info={info}
              scanning={scanning}
              refreshing={refreshing}
              onRefresh={refreshDevices}
              onAddFolder={addFolder}
              onToast={pushToast}
              onDevicesChanged={setDevices}
            />
          ) : section === "gallery" ? (
            <GalleryPage
              t={t}
              devices={devices}
              settings={settings}
              onNavigate={setSection}
              onToast={pushToast}
            />
          ) : section === "transfers" ? (
            <TransfersPage
              t={t}
              live={live}
              summary={summary}
              onSummary={setSummary}
              onToast={pushToast}
              onNavigate={setSection}
            />
          ) : section === "history" ? (
            <HistoryPage t={t} onToast={pushToast} />
          ) : (
            <SettingsPage
              t={t}
              info={info}
              settings={settings}
              settingsBusy={false}
              onChange={updateSettings}
              onToast={pushToast}
              onInfo={setInfo}
            />
          )}
        </div>
      </main>

      <div className="toasts">
        {toasts.map((toast) => (
          <div key={toast.id} className={`toast toast-${toast.tone}`}>
            <div className="toast-body">
              <div className="toast-title">{toast.title}</div>
              {toast.text ? <div className="toast-text">{toast.text}</div> : null}
            </div>
            <button
              className="icon-btn"
              aria-label={t("error.dismiss")}
              onClick={() =>
                setToasts((prev) => prev.filter((item) => item.id !== toast.id))
              }
            >
              <IconClose width={16} height={16} />
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}

interface TransferGroupLike {
  id: string;
}
