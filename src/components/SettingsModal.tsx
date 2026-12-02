import { useEffect, useState } from "react";
import {
  Check,
  Download,
  Eye,
  EyeOff,
  FolderOpen,
  FolderSync,
  HardDrive,
  KeyRound,
  Loader2,
  RefreshCw,
  RotateCcw,
  Settings,
  Trash2,
  X,
} from "lucide-react";
import {
  changeBackupsDir,
  checkForUpdates,
  extractErrorMessage,
  getAppVersion,
  getSettings,
  getStorageInfo,
  installUpdate,
  openPathInExplorer,
  pickFolderDialog,
  pruneAllAutoSnapshots,
  saveSettings,
} from "../api/tauri";
import type {
  AppSettings,
  StorageInfo,
  UpdateCheckResult,
  UpdateDownloadProgress,
} from "../types";
import { formatBytes } from "../utils/format";

interface SettingsModalProps {
  isOpen: boolean;
  onClose: () => void;
  onSettingsUpdated: (settings: AppSettings) => void;
  onPrunedSnapshots: () => Promise<void>;
  updateProgress: UpdateDownloadProgress | null;
  isInstallingUpdate: boolean;
  onUpdateFound: (result: UpdateCheckResult) => void;
  onError: (message: string) => void;
}

const MAX_AUTO_PRESETS = [
  { value: 5, label: "5" },
  { value: 10, label: "10" },
  { value: 20, label: "20" },
  { value: 50, label: "50" },
  { value: 0, label: "Без лимита" },
];

const COOLDOWN_PRESETS = [
  { value: 0, label: "0 мин" },
  { value: 2, label: "2 мин" },
  { value: 5, label: "5 мин" },
  { value: 10, label: "10 мин" },
  { value: 15, label: "15 мин" },
  { value: 30, label: "30 мин" },
];

export function SettingsModal({
  isOpen,
  onClose,
  onSettingsUpdated,
  onPrunedSnapshots,
  updateProgress,
  isInstallingUpdate,
  onUpdateFound,
  onError,
}: SettingsModalProps) {
  const [settings, setSettings] = useState<AppSettings>({
    maxAutoSnapshots: 10,
    autoBackupCooldownMinutes: 5,
    minimizeToTray: true,
    launchOnStartup: false,
    startMinimized: true,
    customBackupsDir: null,
    githubUpdateToken: "",
  });
  const [storage, setStorage] = useState<StorageInfo | null>(null);
  const [appVersion, setAppVersion] = useState<string>("");
  const [isLoading, setIsLoading] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [isPruning, setIsPruning] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const [pendingBackupsDir, setPendingBackupsDir] = useState<string | null | undefined>(
    undefined
  );
  const [moveExistingOnChange, setMoveExistingOnChange] = useState(true);
  const [isChangingDir, setIsChangingDir] = useState(false);

  const [showToken, setShowToken] = useState(false);
  const [isCheckingUpdate, setIsCheckingUpdate] = useState(false);
  const [isStartingInstall, setIsStartingInstall] = useState(false);
  const [updateCheck, setUpdateCheck] = useState<UpdateCheckResult | null>(null);

  useEffect(() => {
    if (!isOpen) {
      return;
    }

    let active = true;
    setNotice(null);
    setPendingBackupsDir(undefined);
    setUpdateCheck(null);
    setIsLoading(true);

    Promise.all([getSettings(), getStorageInfo(), getAppVersion()])
      .then(([loadedSettings, loadedStorage, ver]) => {
        if (!active) {
          return;
        }
        setSettings(loadedSettings);
        setStorage(loadedStorage);
        setAppVersion(ver);
      })
      .catch((err) => {
        if (active) {
          onError(extractErrorMessage(err));
        }
      })
      .finally(() => {
        if (active) {
          setIsLoading(false);
        }
      });

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      active = false;
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [isOpen, onClose, onError]);

  if (!isOpen) {
    return null;
  }

  const handleSave = async () => {
    setNotice(null);
    setIsSaving(true);
    try {
      const normalized: AppSettings = {
        ...settings,
        maxAutoSnapshots: Math.max(0, Math.min(1000, Math.floor(settings.maxAutoSnapshots))),
        autoBackupCooldownMinutes: Math.max(
          0,
          Math.min(1440, Math.floor(settings.autoBackupCooldownMinutes))
        ),
        githubUpdateToken: settings.githubUpdateToken.trim(),
      };
      const saved = await saveSettings(normalized);
      setSettings(saved);
      onSettingsUpdated(saved);
      setNotice("Настройки сохранены.");
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsSaving(false);
    }
  };

  const handlePickBackupsFolder = async () => {
    try {
      const picked = await pickFolderDialog();
      if (picked) {
        setPendingBackupsDir(picked);
        setMoveExistingOnChange((storage?.totalSnapshotsCount ?? 0) > 0);
      }
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const handleConfirmChangeBackupsDir = async () => {
    if (pendingBackupsDir === undefined) {
      return;
    }
    setNotice(null);
    setIsChangingDir(true);
    try {
      const res = await changeBackupsDir(pendingBackupsDir, moveExistingOnChange);
      setStorage(res.storage);
      setSettings((prev) => ({
        ...prev,
        customBackupsDir: res.storage.isCustomDir ? res.storage.backupsDir : null,
      }));
      setPendingBackupsDir(undefined);
      setNotice(res.message);
      await onPrunedSnapshots();
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsChangingDir(false);
    }
  };

  const handlePruneNow = async () => {
    setNotice(null);
    setIsPruning(true);
    try {
      const saved = await saveSettings(settings);
      onSettingsUpdated(saved);
      const removed = await pruneAllAutoSnapshots();
      const updatedStorage = await getStorageInfo();
      setStorage(updatedStorage);
      await onPrunedSnapshots();
      setNotice(
        removed > 0
          ? `Удалено старых автобэкапов: ${removed}. Ручные, закрепленные и защитные снапшоты сохранены.`
          : "Лишних автобэкапов сверх лимита не найдено."
      );
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsPruning(false);
    }
  };

  const handleOpenBackupsDir = async () => {
    if (!storage) {
      return;
    }
    try {
      await openPathInExplorer(storage.backupsDir);
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const handleCheckUpdates = async () => {
    setNotice(null);
    setUpdateCheck(null);
    setIsCheckingUpdate(true);
    try {
      const saved = await saveSettings({
        ...settings,
        githubUpdateToken: settings.githubUpdateToken.trim(),
      });
      setSettings(saved);
      onSettingsUpdated(saved);

      const res = await checkForUpdates();
      setUpdateCheck(res);
      if (res.available) {
        onUpdateFound(res);
      }
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsCheckingUpdate(false);
    }
  };

  const handleInstallUpdate = async () => {
    setIsStartingInstall(true);
    try {
      await installUpdate();
    } catch (err) {
      onError(extractErrorMessage(err));
      setIsStartingInstall(false);
    }
  };

  const installing = isStartingInstall || isInstallingUpdate;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs">
      <div className="flex max-h-[90vh] w-full max-w-2xl flex-col rounded-xl border border-zinc-800 bg-zinc-950 shadow-2xl">
        <div className="flex items-center justify-between border-b border-zinc-800/80 px-5 py-4">
          <div className="flex items-center gap-2.5">
            <Settings className="h-4 w-4 text-indigo-400" />
            <div>
              <h3 className="text-sm font-semibold text-zinc-100">
                Настройки SaveVault
              </h3>
              <p className="text-xs text-zinc-500">
                Хранилище, автобэкап, системный трей, автозапуск и обновления
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-md p-1 text-zinc-500 hover:bg-zinc-900 hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex-1 space-y-5 overflow-y-auto p-5">
          {isLoading ? (
            <div className="flex h-48 items-center justify-center text-xs text-zinc-500">
              <Loader2 className="mr-2 h-4 w-4 animate-spin text-indigo-400" />
              Загрузка настроек...
            </div>
          ) : (
            <>
              <section className="space-y-4 rounded-lg border border-zinc-800/80 bg-zinc-900/35 p-4">
                <h4 className="text-xs font-semibold tracking-wide text-zinc-300 uppercase">
                  Автобэкап и ротация
                </h4>

                <div>
                  <div className="flex items-center justify-between gap-2">
                    <label className="text-xs font-medium text-zinc-200">
                      Максимум автобэкапов на игру
                    </label>
                    <div className="flex items-center gap-1.5">
                      <input
                        type="number"
                        min={0}
                        max={1000}
                        value={settings.maxAutoSnapshots}
                        onChange={(e) =>
                          setSettings((prev) => ({
                            ...prev,
                            maxAutoSnapshots: Math.max(0, Number(e.target.value) || 0),
                          }))
                        }
                        className="font-mono-path w-20 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1 text-right text-xs text-zinc-100 focus:border-indigo-500 focus:outline-none"
                      />
                      <span className="text-xs text-zinc-500">шт.</span>
                    </div>
                  </div>
                  <div className="mt-2 flex flex-wrap items-center gap-1.5">
                    {MAX_AUTO_PRESETS.map((preset) => (
                      <button
                        key={preset.value}
                        type="button"
                        onClick={() =>
                          setSettings((prev) => ({
                            ...prev,
                            maxAutoSnapshots: preset.value,
                          }))
                        }
                        className={`rounded-md border px-2.5 py-1 text-xs transition-colors ${
                          settings.maxAutoSnapshots === preset.value
                            ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-200"
                            : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                        }`}
                      >
                        {preset.label}
                      </button>
                    ))}
                  </div>
                  <p className="mt-2 text-[11px] leading-relaxed text-zinc-500">
                    Удаляются только самые старые незакрепленные архивы с тегом «Авто». Ручные,
                    закрепленные и защитные бэкапы не затрагиваются. Значение 0 отключает лимит.
                  </p>
                </div>

                <div className="border-t border-zinc-800/80 pt-4">
                  <div className="flex items-center justify-between gap-2">
                    <label className="text-xs font-medium text-zinc-200">
                      Кулдаун между автобэкапами
                    </label>
                    <div className="flex items-center gap-1.5">
                      <input
                        type="number"
                        min={0}
                        max={1440}
                        value={settings.autoBackupCooldownMinutes}
                        onChange={(e) =>
                          setSettings((prev) => ({
                            ...prev,
                            autoBackupCooldownMinutes: Math.max(
                              0,
                              Number(e.target.value) || 0
                            ),
                          }))
                        }
                        className="font-mono-path w-20 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1 text-right text-xs text-zinc-100 focus:border-indigo-500 focus:outline-none"
                      />
                      <span className="text-xs text-zinc-500">мин.</span>
                    </div>
                  </div>
                  <div className="mt-2 flex flex-wrap items-center gap-1.5">
                    {COOLDOWN_PRESETS.map((preset) => (
                      <button
                        key={preset.value}
                        type="button"
                        onClick={() =>
                          setSettings((prev) => ({
                            ...prev,
                            autoBackupCooldownMinutes: preset.value,
                          }))
                        }
                        className={`rounded-md border px-2.5 py-1 text-xs transition-colors ${
                          settings.autoBackupCooldownMinutes === preset.value
                            ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-200"
                            : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                        }`}
                      >
                        {preset.label}
                      </button>
                    ))}
                  </div>
                  <p className="mt-2 text-[11px] leading-relaxed text-zinc-500">
                    Защита от частых квиксейвов: не чаще одного автобэкапа за указанный
                    интервал. Изменения за время кулдауна сохранятся автоматически после его
                    окончания.
                  </p>
                </div>
              </section>

              {storage && (
                <section className="space-y-3 rounded-lg border border-zinc-800/80 bg-zinc-900/35 p-4">
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 text-xs font-semibold text-zinc-300 uppercase">
                        <HardDrive className="h-3.5 w-3.5 text-zinc-500" />
                        Папка хранения бэкапов
                        {storage.isCustomDir && (
                          <span className="rounded border border-indigo-500/30 bg-indigo-500/15 px-1.5 py-0.2 text-[10px] font-medium text-indigo-300 normal-case">
                            Пользовательская
                          </span>
                        )}
                      </div>
                      <div className="mt-1.5 text-xs text-zinc-300">
                        Занято:{" "}
                        <span className="font-mono-path font-semibold text-zinc-100">
                          {formatBytes(storage.totalBackupsBytes)}
                        </span>
                        <span className="mx-2 text-zinc-700">|</span>
                        Снапшотов: {storage.totalSnapshotsCount}
                      </div>
                      <div
                        className="font-mono-path mt-1 truncate text-[11px] text-zinc-400"
                        title={storage.backupsDir}
                      >
                        {storage.backupsDir}
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5">
                      <button
                        type="button"
                        onClick={handlePickBackupsFolder}
                        disabled={isChangingDir}
                        className="inline-flex items-center gap-1.5 rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs font-medium text-zinc-200 hover:border-indigo-500/50 hover:bg-indigo-500/15"
                      >
                        <FolderSync className="h-3.5 w-3.5" />
                        Выбрать папку...
                      </button>
                      {storage.isCustomDir && (
                        <button
                          type="button"
                          onClick={() => {
                            setPendingBackupsDir(null);
                            setMoveExistingOnChange(storage.totalSnapshotsCount > 0);
                          }}
                          disabled={isChangingDir}
                          title="Вернуть папку по умолчанию"
                          className="inline-flex items-center gap-1 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                        >
                          <RotateCcw className="h-3.5 w-3.5" />
                          По умолчанию
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={handleOpenBackupsDir}
                        className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-900"
                      >
                        <FolderOpen className="h-3.5 w-3.5" />
                        Открыть
                      </button>
                      <button
                        type="button"
                        onClick={handlePruneNow}
                        disabled={isPruning || settings.maxAutoSnapshots === 0}
                        className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-300 hover:border-amber-500/40 hover:text-amber-200 disabled:opacity-40"
                      >
                        {isPruning ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Trash2 className="h-3.5 w-3.5" />
                        )}
                        Очистить авто
                      </button>
                    </div>
                  </div>

                  {pendingBackupsDir !== undefined && (
                    <div className="rounded-md border border-indigo-500/30 bg-indigo-500/10 p-3 text-xs">
                      <div className="font-medium text-indigo-200">
                        {pendingBackupsDir === null
                          ? "Вернуть папку бэкапов по умолчанию:"
                          : "Новая папка для бэкапов:"}
                      </div>
                      <div className="font-mono-path mt-1 truncate text-[11px] text-zinc-200">
                        {pendingBackupsDir ?? storage.defaultBackupsDir}
                      </div>
                      {storage.totalSnapshotsCount > 0 && (
                        <label className="mt-2.5 flex cursor-pointer items-center gap-2 text-xs text-zinc-200 select-none">
                          <input
                            type="checkbox"
                            checked={moveExistingOnChange}
                            onChange={(e) => setMoveExistingOnChange(e.target.checked)}
                            className="h-3.5 w-3.5 rounded border-zinc-700 bg-zinc-900 accent-indigo-500"
                          />
                          Перенести существующие архивы ({storage.totalSnapshotsCount} шт.) в
                          новую папку
                        </label>
                      )}
                      <div className="mt-3 flex items-center gap-2">
                        <button
                          type="button"
                          onClick={handleConfirmChangeBackupsDir}
                          disabled={isChangingDir}
                          className="inline-flex items-center gap-1.5 rounded-md bg-indigo-500 px-3 py-1 font-medium text-white hover:bg-indigo-400 disabled:opacity-50"
                        >
                          {isChangingDir && (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          )}
                          Применить
                        </button>
                        <button
                          type="button"
                          onClick={() => setPendingBackupsDir(undefined)}
                          disabled={isChangingDir}
                          className="rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-zinc-300 hover:bg-zinc-800"
                        >
                          Отмена
                        </button>
                      </div>
                    </div>
                  )}
                </section>
              )}

              <section className="space-y-3 rounded-lg border border-zinc-800/80 bg-zinc-900/35 p-4">
                <h4 className="text-xs font-semibold tracking-wide text-zinc-300 uppercase">
                  Системный трей и Windows
                </h4>

                <div className="flex items-start justify-between gap-4">
                  <div>
                    <div className="text-xs font-medium text-zinc-200">
                      Сворачивать в системный трей при закрытии окна
                    </div>
                    <p className="mt-0.5 text-[11px] text-zinc-500">
                      При нажатии крестика приложение остается в трее и продолжает фоновый
                      автобэкап. Полный выход доступен через меню иконки в трее.
                    </p>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={settings.minimizeToTray}
                    onClick={() =>
                      setSettings((prev) => ({
                        ...prev,
                        minimizeToTray: !prev.minimizeToTray,
                      }))
                    }
                    className={`relative mt-0.5 inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors ${
                      settings.minimizeToTray ? "bg-emerald-500" : "bg-zinc-700"
                    }`}
                  >
                    <span
                      className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                        settings.minimizeToTray ? "translate-x-4.5" : "translate-x-0.5"
                      }`}
                    />
                  </button>
                </div>

                <div className="flex items-start justify-between gap-4 border-t border-zinc-800/80 pt-3">
                  <div>
                    <div className="text-xs font-medium text-zinc-200">
                      Автозапуск вместе с Windows
                    </div>
                    <p className="mt-0.5 text-[11px] text-zinc-500">
                      Добавляет SaveVault в автозагрузку текущего пользователя Windows
                      (реестр HKCU\...\Run).
                    </p>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={settings.launchOnStartup}
                    onClick={() =>
                      setSettings((prev) => ({
                        ...prev,
                        launchOnStartup: !prev.launchOnStartup,
                      }))
                    }
                    className={`relative mt-0.5 inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors ${
                      settings.launchOnStartup ? "bg-emerald-500" : "bg-zinc-700"
                    }`}
                  >
                    <span
                      className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                        settings.launchOnStartup ? "translate-x-4.5" : "translate-x-0.5"
                      }`}
                    />
                  </button>
                </div>

                <div
                  className={`flex items-start justify-between gap-4 border-t border-zinc-800/80 pt-3 ${
                    settings.launchOnStartup ? "" : "opacity-50"
                  }`}
                >
                  <div>
                    <div className="text-xs font-medium text-zinc-200">
                      Запускать свернутым в трей при автозапуске
                    </div>
                    <p className="mt-0.5 text-[11px] text-zinc-500">
                      Передает флаг --minimized при старте системы, чтобы окно не открывалось
                      поверх рабочего стола.
                    </p>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    disabled={!settings.launchOnStartup}
                    aria-checked={settings.startMinimized}
                    onClick={() =>
                      setSettings((prev) => ({
                        ...prev,
                        startMinimized: !prev.startMinimized,
                      }))
                    }
                    className={`relative mt-0.5 inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors disabled:cursor-not-allowed ${
                      settings.startMinimized ? "bg-emerald-500" : "bg-zinc-700"
                    }`}
                  >
                    <span
                      className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                        settings.startMinimized ? "translate-x-4.5" : "translate-x-0.5"
                      }`}
                    />
                  </button>
                </div>
              </section>

              <section className="space-y-3 rounded-lg border border-zinc-800/80 bg-zinc-900/35 p-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h4 className="text-xs font-semibold tracking-wide text-zinc-300 uppercase">
                      Обновления приложения
                    </h4>
                    <p className="mt-0.5 text-[11px] text-zinc-500">
                      Текущая версия:{" "}
                      <span className="font-mono-path text-zinc-300">
                        v{appVersion || "1.0.0"}
                      </span>{" "}
                      · Проверка цифровой подписи включена
                    </p>
                  </div>

                  <button
                    type="button"
                    onClick={handleCheckUpdates}
                    disabled={isCheckingUpdate || installing}
                    className="inline-flex items-center gap-1.5 rounded-md border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:border-indigo-500/50 hover:bg-indigo-500/15 disabled:opacity-50"
                  >
                    {isCheckingUpdate ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <RefreshCw className="h-3.5 w-3.5" />
                    )}
                    Проверить обновления
                  </button>
                </div>

                <div>
                  <label className="flex items-center gap-1.5 text-xs font-medium text-zinc-300">
                    <KeyRound className="h-3.5 w-3.5 text-zinc-500" />
                    GitHub Token (для приватного репозитория)
                  </label>
                  <div className="mt-1.5 flex items-center gap-2">
                    <input
                      type={showToken ? "text" : "password"}
                      value={settings.githubUpdateToken}
                      onChange={(e) =>
                        setSettings((prev) => ({
                          ...prev,
                          githubUpdateToken: e.target.value,
                        }))
                      }
                      placeholder="github_pat_... (не требуется для публичного репозитория)"
                      className="font-mono-path flex-1 rounded-md border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-600 focus:border-indigo-500 focus:outline-none"
                    />
                    <button
                      type="button"
                      onClick={() => setShowToken((prev) => !prev)}
                      title={showToken ? "Скрыть токен" : "Показать токен"}
                      className="rounded-md border border-zinc-800 bg-zinc-950 p-1.5 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                    >
                      {showToken ? (
                        <EyeOff className="h-3.5 w-3.5" />
                      ) : (
                        <Eye className="h-3.5 w-3.5" />
                      )}
                    </button>
                  </div>
                  <p className="mt-1.5 text-[11px] leading-relaxed text-zinc-500">
                    Хранится только локально в вашей базе SQLite. Создайте Fine-grained PAT с
                    правом Contents: Read-only для репозитория Mirakurinya/savevault. Если
                    сделаете репозиторий публичным — поле можно оставить пустым.
                  </p>
                </div>

                {updateCheck && (
                  <div
                    className={`rounded-md border p-3 text-xs ${
                      updateCheck.available
                        ? "border-indigo-500/40 bg-indigo-500/10 text-indigo-100"
                        : updateCheck.needsTokenHint
                          ? "border-amber-500/30 bg-amber-500/10 text-amber-200"
                          : "border-zinc-800 bg-zinc-950 text-zinc-300"
                    }`}
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span>{updateCheck.message}</span>
                      {updateCheck.available && (
                        <button
                          type="button"
                          onClick={handleInstallUpdate}
                          disabled={installing}
                          className="inline-flex items-center gap-1.5 rounded-md bg-indigo-500 px-3 py-1 font-medium text-white hover:bg-indigo-400 disabled:opacity-50"
                        >
                          {installing ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Download className="h-3.5 w-3.5" />
                          )}
                          {installing ? "Установка..." : "Обновить и перезапустить"}
                        </button>
                      )}
                    </div>
                    {updateCheck.releaseNotes && (
                      <p className="mt-1.5 text-[11px] whitespace-pre-wrap text-zinc-400">
                        {updateCheck.releaseNotes}
                      </p>
                    )}
                    {installing && updateProgress && (
                      <div className="mt-2.5">
                        <div className="flex items-center justify-between text-[11px] text-indigo-200">
                          <span>
                            {updateProgress.stage === "installing"
                              ? "Проверка подписи и установка..."
                              : "Скачивание обновления..."}
                          </span>
                          <span className="font-mono-path">{updateProgress.percent}%</span>
                        </div>
                        <div className="mt-1 h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
                          <div
                            className="h-full rounded-full bg-indigo-400 transition-all duration-200"
                            style={{ width: `${Math.max(4, updateProgress.percent)}%` }}
                          />
                        </div>
                      </div>
                    )}
                  </div>
                )}
              </section>

              {notice && (
                <div className="flex items-center justify-between rounded-md border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2 text-xs text-emerald-200">
                  <span>{notice}</span>
                  <button
                    type="button"
                    onClick={() => setNotice(null)}
                    className="rounded p-0.5 opacity-75 hover:opacity-100"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                </div>
              )}
            </>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-zinc-800/80 px-5 py-3.5">
          <button
            type="button"
            onClick={onClose}
            className="rounded-md border border-zinc-800 bg-zinc-900 px-3.5 py-1.5 text-xs text-zinc-300 hover:bg-zinc-800"
          >
            Закрыть
          </button>
          <button
            type="button"
            onClick={handleSave}
            disabled={isSaving || isLoading}
            className="inline-flex items-center gap-1.5 rounded-md bg-indigo-500 px-4 py-1.5 text-xs font-medium text-white hover:bg-indigo-400 disabled:opacity-50"
          >
            {isSaving ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Check className="h-3.5 w-3.5" />
            )}
            Сохранить настройки
          </button>
        </div>
      </div>
    </div>
  );
}
