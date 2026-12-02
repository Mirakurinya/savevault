import { useCallback, useEffect, useState } from "react";
import { AlertCircle, CheckCircle2, Download, Loader2, X } from "lucide-react";
import {
  addCustomGame,
  addGamePath,
  checkForUpdates,
  createSnapshot,
  deleteTrackedGame,
  extractErrorMessage,
  getManifestStatus,
  getSettings,
  getTrackedGames,
  getWatcherStatus,
  importGames,
  installUpdate,
  onAutoBackupCreated,
  onScanProgress,
  onUpdateDownloadProgress,
  removeGamePath,
  scanPc,
  setGameBackupPolicy,
  toggleAutoBackup,
} from "./api/tauri";
import { MainLayout } from "./components/MainLayout";
import { ScanView } from "./components/ScanView";
import { SettingsModal } from "./components/SettingsModal";
import type {
  AddCustomGameRequest,
  AppSettings,
  GameWithPaths,
  ImportGameRequest,
  ManifestStatus,
  ScanProgress,
  ScanResult,
  UpdateCheckResult,
  UpdateDownloadProgress,
  WatcherStatus,
} from "./types";
import { formatBytes } from "./utils/format";

type ActiveScreen = "scan" | "main";

const DEFAULT_SETTINGS: AppSettings = {
  maxAutoSnapshots: 10,
  autoBackupCooldownMinutes: 5,
  minimizeToTray: true,
  launchOnStartup: false,
  startMinimized: true,
  customBackupsDir: null,
  githubUpdateToken: "",
};

export function App() {
  const [isInitializing, setIsInitializing] = useState(true);
  const [screen, setScreen] = useState<ActiveScreen>("scan");
  const [trackedGames, setTrackedGames] = useState<GameWithPaths[]>([]);
  const [selectedGameId, setSelectedGameId] = useState<number | null>(null);
  const [manifestStatus, setManifestStatus] = useState<ManifestStatus | null>(null);
  const [watcherStatus, setWatcherStatus] = useState<WatcherStatus | null>(null);
  const [appSettings, setAppSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [isSettingsOpen, setIsSettingsOpen] = useState(false);
  const [scanResult, setScanResult] = useState<ScanResult | null>(null);
  const [isScanning, setIsScanning] = useState(false);
  const [scanProgress, setScanProgress] = useState<ScanProgress | null>(null);
  const [isImporting, setIsImporting] = useState(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [autoBackupToast, setAutoBackupToast] = useState<string | null>(null);
  const [snapshotRefreshTrigger, setSnapshotRefreshTrigger] = useState(0);

  const [availableUpdate, setAvailableUpdate] = useState<UpdateCheckResult | null>(null);
  const [updateProgress, setUpdateProgress] = useState<UpdateDownloadProgress | null>(null);
  const [isInstallingUpdate, setIsInstallingUpdate] = useState(false);

  useEffect(() => {
    let active = true;

    const bootstrap = async () => {
      try {
        const [games, status, watcher, settings] = await Promise.all([
          getTrackedGames(),
          getManifestStatus(),
          getWatcherStatus(),
          getSettings(),
        ]);
        if (!active) {
          return;
        }
        setTrackedGames(games);
        setManifestStatus(status);
        setWatcherStatus(watcher);
        setAppSettings(settings);
        if (games.length > 0) {
          setSelectedGameId(games[0].id);
          setScreen("main");
        } else {
          setScreen("scan");
        }
      } catch (err) {
        if (active) {
          setErrorMessage(extractErrorMessage(err));
        }
      } finally {
        if (active) {
          setIsInitializing(false);
        }
      }
    };

    bootstrap();

    const updateTimer = window.setTimeout(() => {
      checkForUpdates()
        .then((res) => {
          if (active && res.available) {
            setAvailableUpdate(res);
          }
        })
        .catch(() => {});
    }, 2500);

    let unlistenScan: (() => void) | null = null;
    onScanProgress((payload) => {
      if (active) {
        setScanProgress(payload);
      }
    })
      .then((fn) => {
        if (active) {
          unlistenScan = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});

    let unlistenAutoBackup: (() => void) | null = null;
    onAutoBackupCreated((payload) => {
      if (!active) {
        return;
      }
      setAutoBackupToast(
        `Автобэкап создан: ${payload.gameName} (${formatBytes(payload.snapshot.sizeBytes)})`
      );
      setSnapshotRefreshTrigger((prev) => prev + 1);
      getTrackedGames()
        .then((updated) => {
          if (active) {
            setTrackedGames(updated);
          }
        })
        .catch(() => {});
    })
      .then((fn) => {
        if (active) {
          unlistenAutoBackup = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});

    let unlistenUpdateProgress: (() => void) | null = null;
    onUpdateDownloadProgress((payload) => {
      if (active) {
        setUpdateProgress(payload);
      }
    })
      .then((fn) => {
        if (active) {
          unlistenUpdateProgress = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});

    return () => {
      active = false;
      window.clearTimeout(updateTimer);
      if (unlistenScan) {
        unlistenScan();
      }
      if (unlistenAutoBackup) {
        unlistenAutoBackup();
      }
      if (unlistenUpdateProgress) {
        unlistenUpdateProgress();
      }
    };
  }, []);

  useEffect(() => {
    if (!autoBackupToast) {
      return;
    }
    const timer = window.setTimeout(() => {
      setAutoBackupToast(null);
    }, 6000);
    return () => window.clearTimeout(timer);
  }, [autoBackupToast]);

  const handleInstallBannerUpdate = useCallback(async () => {
    setErrorMessage(null);
    setIsInstallingUpdate(true);
    try {
      await installUpdate();
    } catch (err) {
      setErrorMessage(extractErrorMessage(err));
      setIsInstallingUpdate(false);
    }
  }, []);

  const handleStartScan = useCallback(async (refreshManifest: boolean) => {
    setErrorMessage(null);
    setIsScanning(true);
    setScanProgress({
      stage: "init",
      message: "Запуск сканирования...",
      percent: 5,
      discoveredCount: 0,
    });
    try {
      const result = await scanPc(refreshManifest);
      setScanResult(result);
      setManifestStatus(result.manifestStatus);
    } catch (err) {
      setErrorMessage(extractErrorMessage(err));
    } finally {
      setIsScanning(false);
    }
  }, []);

  const handleImportSelected = useCallback(async (games: ImportGameRequest[]) => {
    setErrorMessage(null);
    setIsImporting(true);
    try {
      const updated = await importGames(games);
      const status = await getWatcherStatus();
      setTrackedGames(updated);
      setWatcherStatus(status);
      if (updated.length > 0) {
        setSelectedGameId(updated[0].id);
        setScreen("main");
      }
    } catch (err) {
      setErrorMessage(extractErrorMessage(err));
    } finally {
      setIsImporting(false);
    }
  }, []);

  const handleAddCustomGame = useCallback(
    async (request: AddCustomGameRequest, createInitialSnapshot: boolean) => {
      setErrorMessage(null);
      const created = await addCustomGame(request);
      if (createInitialSnapshot) {
        try {
          await createSnapshot(created.id, "manual", "Первый снапшот");
        } catch (err) {
          setErrorMessage(extractErrorMessage(err));
        }
      }
      const [updated, status] = await Promise.all([
        getTrackedGames(),
        getWatcherStatus(),
      ]);
      setTrackedGames(updated);
      setWatcherStatus(status);
      setSelectedGameId(created.id);
      setScreen("main");
    },
    []
  );

  const handleAddGamePath = useCallback(
    async (gameId: number, path: string, category: string) => {
      setErrorMessage(null);
      await addGamePath(gameId, path, category);
      const [updated, status] = await Promise.all([
        getTrackedGames(),
        getWatcherStatus(),
      ]);
      setTrackedGames(updated);
      setWatcherStatus(status);
    },
    []
  );

  const handleRemoveGamePath = useCallback(
    async (gameId: number, pathId: number) => {
      setErrorMessage(null);
      try {
        await removeGamePath(gameId, pathId);
        const [updated, status] = await Promise.all([
          getTrackedGames(),
          getWatcherStatus(),
        ]);
        setTrackedGames(updated);
        setWatcherStatus(status);
      } catch (err) {
        setErrorMessage(extractErrorMessage(err));
      }
    },
    []
  );

  const handleToggleAutoBackup = useCallback(
    async (gameId: number, enabled: boolean) => {
      setErrorMessage(null);
      try {
        const status = await toggleAutoBackup(gameId, enabled);
        setWatcherStatus(status);
        setTrackedGames((prev) =>
          prev.map((g) => (g.id === gameId ? { ...g, autoBackup: enabled } : g))
        );
      } catch (err) {
        setErrorMessage(extractErrorMessage(err));
      }
    },
    []
  );

  const handleUpdateGamePolicy = useCallback(
    async (
      gameId: number,
      maxAutoSnapshotsOverride: number | null,
      autoCooldownMinutesOverride: number | null
    ) => {
      setErrorMessage(null);
      const updated = await setGameBackupPolicy(
        gameId,
        maxAutoSnapshotsOverride,
        autoCooldownMinutesOverride
      );
      setTrackedGames((prev) =>
        prev.map((g) => (g.id === gameId ? updated : g))
      );
    },
    []
  );

  const handleDeleteGame = useCallback(async (gameId: number) => {
    setErrorMessage(null);
    try {
      await deleteTrackedGame(gameId);
      const status = await getWatcherStatus();
      setWatcherStatus(status);
      setTrackedGames((prev) => {
        const next = prev.filter((g) => g.id !== gameId);
        if (next.length === 0) {
          setSelectedGameId(null);
          setScreen("scan");
        } else {
          setSelectedGameId((current) => (current === gameId ? next[0].id : current));
        }
        return next;
      });
    } catch (err) {
      setErrorMessage(extractErrorMessage(err));
    }
  }, []);

  const handleRefreshGames = useCallback(async () => {
    try {
      const [updated, status] = await Promise.all([
        getTrackedGames(),
        getWatcherStatus(),
      ]);
      setTrackedGames(updated);
      setWatcherStatus(status);
      setSnapshotRefreshTrigger((prev) => prev + 1);
    } catch (err) {
      setErrorMessage(extractErrorMessage(err));
    }
  }, []);

  if (isInitializing) {
    return (
      <div className="flex h-full items-center justify-center bg-zinc-950 text-zinc-400">
        <div className="flex items-center gap-2.5 text-sm">
          <Loader2 className="h-4 w-4 animate-spin text-indigo-400" />
          <span>Загрузка SaveVault...</span>
        </div>
      </div>
    );
  }

  return (
    <div className="relative flex h-full flex-col bg-zinc-950">
      {availableUpdate && (
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-indigo-500/30 bg-indigo-500/12 px-5 py-2 text-xs text-indigo-100">
          <div className="flex items-center gap-2.5">
            <Download className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
            <span>
              Доступно обновление{" "}
              <span className="font-mono-path font-semibold">
                v{availableUpdate.latestVersion}
              </span>{" "}
              <span className="text-indigo-300/70">
                (текущая: v{availableUpdate.currentVersion})
              </span>
            </span>
            {isInstallingUpdate && updateProgress && (
              <span className="font-mono-path rounded bg-indigo-500/20 px-1.5 py-0.5 text-[11px] text-indigo-200">
                {updateProgress.stage === "installing"
                  ? "Установка..."
                  : `${updateProgress.percent}%`}
              </span>
            )}
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleInstallBannerUpdate}
              disabled={isInstallingUpdate}
              className="inline-flex items-center gap-1.5 rounded-md bg-indigo-500 px-3 py-1 font-medium text-white transition-colors hover:bg-indigo-400 disabled:opacity-50"
            >
              {isInstallingUpdate && <Loader2 className="h-3 w-3 animate-spin" />}
              {isInstallingUpdate ? "Обновление..." : "Обновить"}
            </button>
            {!isInstallingUpdate && (
              <button
                type="button"
                onClick={() => setAvailableUpdate(null)}
                className="rounded p-0.5 text-indigo-300 hover:bg-indigo-500/20"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
        </div>
      )}

      {errorMessage && (
        <div className="flex items-center justify-between gap-3 border-b border-red-500/30 bg-red-500/10 px-5 py-2.5 text-xs text-red-200">
          <div className="flex items-center gap-2">
            <AlertCircle className="h-4 w-4 shrink-0 text-red-400" />
            <span>{errorMessage}</span>
          </div>
          <button
            type="button"
            onClick={() => setErrorMessage(null)}
            className="rounded p-0.5 text-red-300 hover:bg-red-500/20"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      {autoBackupToast && (
        <div className="fixed right-5 bottom-5 z-40 flex items-center gap-2.5 rounded-lg border border-emerald-500/30 bg-zinc-900 px-4 py-2.5 text-xs text-emerald-200 shadow-xl">
          <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
          <span>{autoBackupToast}</span>
          <button
            type="button"
            onClick={() => setAutoBackupToast(null)}
            className="rounded p-0.5 text-zinc-400 hover:text-zinc-200"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      <div className="min-h-0 flex-1">
        {screen === "scan" ? (
          <ScanView
            hasTrackedGames={trackedGames.length > 0}
            manifestStatus={manifestStatus}
            scanResult={scanResult}
            isScanning={isScanning}
            progress={scanProgress}
            isImporting={isImporting}
            onStartScan={handleStartScan}
            onImportSelected={handleImportSelected}
            onOpenSettings={() => setIsSettingsOpen(true)}
            onBackToLibrary={() => setScreen("main")}
            onError={setErrorMessage}
          />
        ) : (
          <MainLayout
            games={trackedGames}
            selectedGameId={selectedGameId}
            watcherStatus={watcherStatus}
            appSettings={appSettings}
            snapshotRefreshTrigger={snapshotRefreshTrigger}
            onSelectGame={setSelectedGameId}
            onToggleAutoBackup={handleToggleAutoBackup}
            onUpdateGamePolicy={handleUpdateGamePolicy}
            onDeleteGame={handleDeleteGame}
            onAddCustomGame={handleAddCustomGame}
            onAddGamePath={handleAddGamePath}
            onRemoveGamePath={handleRemoveGamePath}
            onRefreshGames={handleRefreshGames}
            onOpenSettings={() => setIsSettingsOpen(true)}
            onOpenScanner={() => setScreen("scan")}
            onError={setErrorMessage}
          />
        )}
      </div>

      <SettingsModal
        isOpen={isSettingsOpen}
        onClose={() => setIsSettingsOpen(false)}
        onSettingsUpdated={setAppSettings}
        onPrunedSnapshots={handleRefreshGames}
        updateProgress={updateProgress}
        isInstallingUpdate={isInstallingUpdate}
        onUpdateFound={setAvailableUpdate}
        onError={setErrorMessage}
      />
    </div>
  );
}

export default App;
