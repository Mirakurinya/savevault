import { useEffect, useState } from "react";
import {
  Check,
  FolderOpen,
  HardDrive,
  Loader2,
  Settings,
  Trash2,
  X,
} from "lucide-react";
import {
  extractErrorMessage,
  getSettings,
  getStorageInfo,
  openPathInExplorer,
  pruneAllAutoSnapshots,
  saveSettings,
} from "../api/tauri";
import type { AppSettings, StorageInfo } from "../types";
import { formatBytes } from "../utils/format";

interface SettingsModalProps {
  isOpen: boolean;
  onClose: () => void;
  onSettingsUpdated: (settings: AppSettings) => void;
  onPrunedSnapshots: () => Promise<void>;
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
  onError,
}: SettingsModalProps) {
  const [settings, setSettings] = useState<AppSettings>({
    maxAutoSnapshots: 10,
    autoBackupCooldownMinutes: 5,
    minimizeToTray: true,
    launchOnStartup: false,
    startMinimized: true,
  });
  const [storage, setStorage] = useState<StorageInfo | null>(null);
  const [isLoading, setIsLoading] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [isPruning, setIsPruning] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    if (!isOpen) {
      return;
    }

    let active = true;
    setNotice(null);
    setIsLoading(true);

    Promise.all([getSettings(), getStorageInfo()])
      .then(([loadedSettings, loadedStorage]) => {
        if (!active) {
          return;
        }
        setSettings(loadedSettings);
        setStorage(loadedStorage);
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
          ? `Удалено старых автобэкапов: ${removed}. Ручные и защитные снапшоты сохранены.`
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
                Ротация автобэкапов, кулдаун, системный трей и автозапуск Windows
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
                    При превышении лимита удаляются только самые старые архивы с тегом «Авто».
                    Ручные снапшоты и защитные бэкапы («Перед откатом», «Перед конфигом»)
                    никогда не удаляются автоматически. Значение 0 отключает лимит.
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
                    интервал. Если файлы менялись во время кулдауна, актуальное состояние
                    автоматически сохранится сразу по его завершении. Значение 0 оставляет
                    только debounce 5 секунд.
                  </p>
                </div>
              </section>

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

              {storage && (
                <section className="rounded-lg border border-zinc-800/80 bg-zinc-900/35 p-4">
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <div>
                      <div className="flex items-center gap-2 text-xs font-semibold text-zinc-300 uppercase">
                        <HardDrive className="h-3.5 w-3.5 text-zinc-500" />
                        Хранилище архивов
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
                        className="font-mono-path mt-1 truncate text-[11px] text-zinc-500"
                        title={storage.backupsDir}
                      >
                        {storage.backupsDir}
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center gap-2">
                      <button
                        type="button"
                        onClick={handleOpenBackupsDir}
                        className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-900"
                      >
                        <FolderOpen className="h-3.5 w-3.5" />
                        Папка архивов
                      </button>
                      <button
                        type="button"
                        onClick={handlePruneNow}
                        disabled={isPruning || settings.maxAutoSnapshots === 0}
                        className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-300 hover:border-amber-500/40 hover:text-amber-200 disabled:opacity-40"
                      >
                        {isPruning ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Trash2 className="h-3.5 w-3.5" />
                        )}
                        Очистить лишние авто
                      </button>
                    </div>
                  </div>
                </section>
              )}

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
