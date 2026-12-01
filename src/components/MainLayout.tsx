import { useEffect, useMemo, useState } from "react";
import {
  Activity,
  Archive,
  Clock,
  FileCode,
  FilePlus,
  FolderOpen,
  FolderPlus,
  HardDrive,
  Loader2,
  Plus,
  RefreshCw,
  Search,
  Settings,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import {
  extractErrorMessage,
  openPathInExplorer,
  pickFileDialog,
  pickFolderDialog,
} from "../api/tauri";
import type {
  AddCustomGameRequest,
  AppSettings,
  GameWithPaths,
  WatcherStatus,
} from "../types";
import {
  categoryLabel,
  formatBytes,
  formatDateTime,
  formatRelativeTime,
  sourceLabel,
} from "../utils/format";
import { AddCustomGameModal } from "./AddCustomGameModal";
import { ConfigEditorPanel } from "./ConfigEditorPanel";
import { SnapshotsPanel } from "./SnapshotsPanel";

interface MainLayoutProps {
  games: GameWithPaths[];
  selectedGameId: number | null;
  watcherStatus: WatcherStatus | null;
  appSettings: AppSettings;
  snapshotRefreshTrigger: number;
  onSelectGame: (gameId: number) => void;
  onToggleAutoBackup: (gameId: number, enabled: boolean) => Promise<void>;
  onUpdateGamePolicy: (
    gameId: number,
    maxAutoSnapshotsOverride: number | null,
    autoCooldownMinutesOverride: number | null
  ) => Promise<void>;
  onDeleteGame: (gameId: number) => Promise<void>;
  onAddCustomGame: (
    request: AddCustomGameRequest,
    createInitialSnapshot: boolean
  ) => Promise<void>;
  onAddGamePath: (gameId: number, path: string, category: string) => Promise<void>;
  onRemoveGamePath: (gameId: number, pathId: number) => Promise<void>;
  onRefreshGames: () => Promise<void>;
  onOpenSettings: () => void;
  onOpenScanner: () => void;
  onError: (message: string) => void;
}

type DetailTab = "snapshots" | "paths" | "configs";

export function MainLayout({
  games,
  selectedGameId,
  watcherStatus,
  appSettings,
  snapshotRefreshTrigger,
  onSelectGame,
  onToggleAutoBackup,
  onUpdateGamePolicy,
  onDeleteGame,
  onAddCustomGame,
  onAddGamePath,
  onRemoveGamePath,
  onRefreshGames,
  onOpenSettings,
  onOpenScanner,
  onError,
}: MainLayoutProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [activeTab, setActiveTab] = useState<DetailTab>("snapshots");
  const [confirmDeleteId, setConfirmDeleteId] = useState<number | null>(null);
  const [isAddGameOpen, setIsAddGameOpen] = useState(false);

  const [showPolicyBar, setShowPolicyBar] = useState(false);
  const [policyMaxInput, setPolicyMaxInput] = useState("");
  const [policyCooldownInput, setPolicyCooldownInput] = useState("");
  const [isSavingPolicy, setIsSavingPolicy] = useState(false);

  const [showAddPathBar, setShowAddPathBar] = useState(false);
  const [newPathValue, setNewPathValue] = useState("");
  const [newPathCategory, setNewPathCategory] = useState("save");
  const [isAddingPath, setIsAddingPath] = useState(false);
  const [confirmRemovePathId, setConfirmRemovePathId] = useState<number | null>(null);

  const filteredGames = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) {
      return games;
    }
    return games.filter(
      (g) =>
        g.name.toLowerCase().includes(q) ||
        g.paths.some((p) => p.path.toLowerCase().includes(q))
    );
  }, [games, searchQuery]);

  const selectedGame = useMemo(
    () => games.find((g) => g.id === selectedGameId) ?? games[0] ?? null,
    [games, selectedGameId]
  );

  useEffect(() => {
    if (!selectedGame) {
      return;
    }
    setPolicyMaxInput(
      selectedGame.maxAutoSnapshotsOverride !== null
        ? String(selectedGame.maxAutoSnapshotsOverride)
        : ""
    );
    setPolicyCooldownInput(
      selectedGame.autoCooldownMinutesOverride !== null
        ? String(selectedGame.autoCooldownMinutesOverride)
        : ""
    );
  }, [selectedGame]);

  const handleSaveGamePolicy = async () => {
    if (!selectedGame) {
      return;
    }
    const maxVal =
      policyMaxInput.trim() === ""
        ? null
        : Math.max(0, Math.min(1000, Math.floor(Number(policyMaxInput) || 0)));
    const cooldownVal =
      policyCooldownInput.trim() === ""
        ? null
        : Math.max(0, Math.min(1440, Math.floor(Number(policyCooldownInput) || 0)));

    setIsSavingPolicy(true);
    try {
      await onUpdateGamePolicy(selectedGame.id, maxVal, cooldownVal);
      setShowPolicyBar(false);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsSavingPolicy(false);
    }
  };

  const handleResetGamePolicy = async () => {
    if (!selectedGame) {
      return;
    }
    setIsSavingPolicy(true);
    try {
      await onUpdateGamePolicy(selectedGame.id, null, null);
      setPolicyMaxInput("");
      setPolicyCooldownInput("");
      setShowPolicyBar(false);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsSavingPolicy(false);
    }
  };

  const handleOpenPath = async (path: string) => {
    try {
      await openPathInExplorer(path);
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const handlePickPathFolder = async () => {
    try {
      const picked = await pickFolderDialog();
      if (picked) {
        setNewPathValue(picked);
      }
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const handlePickPathFile = async () => {
    try {
      const picked = await pickFileDialog();
      if (picked) {
        setNewPathValue(picked);
        if (newPathCategory === "save") {
          setNewPathCategory("config");
        }
      }
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const handleSubmitNewPath = async () => {
    if (!selectedGame || !newPathValue.trim()) {
      return;
    }
    setIsAddingPath(true);
    try {
      await onAddGamePath(selectedGame.id, newPathValue.trim(), newPathCategory);
      setNewPathValue("");
      setShowAddPathBar(false);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsAddingPath(false);
    }
  };

  return (
    <div className="flex h-full bg-zinc-950 text-zinc-100">
      <aside className="flex w-72 shrink-0 flex-col border-r border-zinc-800/80 bg-zinc-950">
        <div className="flex items-center justify-between border-b border-zinc-800/80 px-4 py-3.5">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-4 w-4 text-indigo-400" />
            <span className="text-sm font-semibold tracking-tight text-zinc-100">
              SaveVault
            </span>
          </div>
          <div className="flex items-center gap-1.5">
            <span className="rounded bg-zinc-900 px-1.5 py-0.5 text-[11px] font-medium text-zinc-400">
              {games.length}
            </span>
            <button
              type="button"
              onClick={onOpenSettings}
              title="Настройки приложения"
              className="rounded-md p-1.5 text-zinc-400 transition-colors hover:bg-zinc-900 hover:text-zinc-100"
            >
              <Settings className="h-4 w-4" />
            </button>
          </div>
        </div>

        <div className="border-b border-zinc-800/80 p-3">
          <div className="relative">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-zinc-500" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Поиск игр..."
              className="w-full rounded-md border border-zinc-800 bg-zinc-900 py-1.5 pr-2.5 pl-8 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
            />
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-2">
          {filteredGames.length === 0 ? (
            <div className="px-3 py-8 text-center text-xs text-zinc-500">
              Игры не найдены
            </div>
          ) : (
            <div className="space-y-1">
              {filteredGames.map((game) => {
                const isActive = selectedGame?.id === game.id;
                return (
                  <button
                    key={game.id}
                    type="button"
                    onClick={() => {
                      setConfirmDeleteId(null);
                      setConfirmRemovePathId(null);
                      setShowAddPathBar(false);
                      setShowPolicyBar(false);
                      onSelectGame(game.id);
                    }}
                    className={`w-full rounded-md px-3 py-2.5 text-left transition-colors ${
                      isActive
                        ? "bg-zinc-900 text-zinc-100 ring-1 ring-zinc-700/80"
                        : "text-zinc-400 hover:bg-zinc-900/50 hover:text-zinc-200"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="truncate text-xs font-medium">{game.name}</span>
                      <span
                        title={game.autoBackup ? "Автобэкап включен" : "Автобэкап выключен"}
                        className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                          game.autoBackup ? "bg-emerald-400" : "bg-zinc-700"
                        }`}
                      />
                    </div>
                    <div className="mt-1 flex items-center justify-between text-[11px] text-zinc-500">
                      <span className="font-mono-path">
                        {formatBytes(game.totalSizeBytes)}
                        {game.snapshotCount > 0 ? ` · ${game.snapshotCount} сн.` : ""}
                      </span>
                      <span>{formatRelativeTime(game.lastModified)}</span>
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div className="border-t border-zinc-800/80 p-3 space-y-2.5">
          {watcherStatus && (
            <div
              className="flex items-center justify-between rounded-md border border-zinc-800/80 bg-zinc-900/40 px-2.5 py-1.5 text-[11px]"
              title={
                watcherStatus.lastError ??
                `Фоновый мониторинг: ${watcherStatus.watchedGamesCount} игр, ${watcherStatus.watchedPathsCount} путей, debounce ${watcherStatus.debounceSeconds} с`
              }
            >
              <div className="flex items-center gap-1.5 text-zinc-400">
                <Activity
                  className={`h-3 w-3 ${
                    watcherStatus.active && watcherStatus.watchedPathsCount > 0
                      ? "text-emerald-400"
                      : "text-zinc-600"
                  }`}
                />
                <span>
                  {watcherStatus.active
                    ? `Мониторинг: ${watcherStatus.watchedGamesCount} игр`
                    : "Мониторинг выкл."}
                </span>
              </div>
              <span className="font-mono-path text-[10px] text-zinc-500">
                {watcherStatus.debounceSeconds}с
              </span>
            </div>
          )}

          <div className="grid grid-cols-2 gap-2">
            <button
              type="button"
              onClick={() => setIsAddGameOpen(true)}
              className="inline-flex items-center justify-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-2 text-xs font-medium text-zinc-200 transition-colors hover:border-zinc-700 hover:bg-zinc-800"
            >
              <Plus className="h-3.5 w-3.5" />
              Добавить
            </button>
            <button
              type="button"
              onClick={onOpenScanner}
              className="inline-flex items-center justify-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-2 text-xs font-medium text-zinc-200 transition-colors hover:border-zinc-700 hover:bg-zinc-800"
            >
              <RefreshCw className="h-3.5 w-3.5" />
              Скан ПК
            </button>
          </div>
        </div>
      </aside>

      <main className="flex min-w-0 flex-1 flex-col">
        {selectedGame ? (
          <>
            <header className="border-b border-zinc-800/80 px-6 py-4">
              <div className="flex flex-wrap items-start justify-between gap-4">
                <div>
                  <div className="flex flex-wrap items-center gap-2.5">
                    <h2 className="text-lg font-semibold tracking-tight text-zinc-100">
                      {selectedGame.name}
                    </h2>
                    <span className="rounded bg-zinc-800 px-2 py-0.5 text-[11px] font-medium text-zinc-300">
                      {sourceLabel(selectedGame.source)}
                    </span>
                    {selectedGame.steamAppid && (
                      <span className="font-mono-path rounded border border-zinc-800 px-2 py-0.5 text-[11px] text-zinc-500">
                        AppID {selectedGame.steamAppid}
                      </span>
                    )}
                  </div>
                  <div className="mt-1.5 flex flex-wrap items-center gap-4 text-xs text-zinc-400">
                    <span className="flex items-center gap-1.5">
                      <HardDrive className="h-3.5 w-3.5 text-zinc-500" />
                      <span className="font-mono-path">
                        {formatBytes(selectedGame.totalSizeBytes)}
                      </span>
                    </span>
                    <span className="flex items-center gap-1.5">
                      <Clock className="h-3.5 w-3.5 text-zinc-500" />
                      Изменено: {formatDateTime(selectedGame.lastModified)}
                    </span>
                    <span>Снапшотов: {selectedGame.snapshotCount}</span>
                  </div>
                </div>

                <div className="flex items-center gap-2">
                  <label className="flex cursor-pointer items-center gap-2.5 rounded-md border border-zinc-800 bg-zinc-900/70 px-3 py-1.5 text-xs text-zinc-300 select-none">
                    <span>Автобэкап</span>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={selectedGame.autoBackup}
                      onClick={() =>
                        onToggleAutoBackup(selectedGame.id, !selectedGame.autoBackup)
                      }
                      className={`relative inline-flex h-4 w-7 items-center rounded-full transition-colors ${
                        selectedGame.autoBackup ? "bg-emerald-500" : "bg-zinc-700"
                      }`}
                    >
                      <span
                        className={`inline-block h-3 w-3 rounded-full bg-white transition-transform ${
                          selectedGame.autoBackup ? "translate-x-3.5" : "translate-x-0.5"
                        }`}
                      />
                    </button>
                  </label>

                  <button
                    type="button"
                    onClick={() => setShowPolicyBar((prev) => !prev)}
                    title="Лимит автобэкапов и кулдаун для этой игры"
                    className={`rounded-md border p-1.5 transition-colors ${
                      selectedGame.maxAutoSnapshotsOverride !== null ||
                      selectedGame.autoCooldownMinutesOverride !== null
                        ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-300"
                        : "border-zinc-800 bg-zinc-900 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                    }`}
                  >
                    <SlidersHorizontal className="h-3.5 w-3.5" />
                  </button>

                  {confirmDeleteId === selectedGame.id ? (
                    <div className="flex items-center gap-1.5 rounded-md border border-red-500/30 bg-red-500/10 px-2.5 py-1 text-xs">
                      <span className="text-red-300">Удалить из списка?</span>
                      <button
                        type="button"
                        onClick={() => {
                          setConfirmDeleteId(null);
                          onDeleteGame(selectedGame.id);
                        }}
                        className="rounded bg-red-500 px-2 py-0.5 font-medium text-white hover:bg-red-400"
                      >
                        Да
                      </button>
                      <button
                        type="button"
                        onClick={() => setConfirmDeleteId(null)}
                        className="rounded px-1.5 py-0.5 text-zinc-300 hover:bg-zinc-800"
                      >
                        Отмена
                      </button>
                    </div>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setConfirmDeleteId(selectedGame.id)}
                      title="Убрать игру из отслеживания (файлы на диске сохранятся)"
                      className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-400 transition-colors hover:border-red-500/40 hover:text-red-400"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      Убрать
                    </button>
                  )}
                </div>
              </div>

              {showPolicyBar && (
                <div className="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-lg border border-zinc-800 bg-zinc-900/60 px-3.5 py-2.5 text-xs">
                  <div className="flex flex-wrap items-center gap-4">
                    <div className="flex items-center gap-2">
                      <span className="text-zinc-400">Лимит авто (шт.):</span>
                      <input
                        type="number"
                        min={0}
                        max={1000}
                        value={policyMaxInput}
                        onChange={(e) => setPolicyMaxInput(e.target.value)}
                        placeholder={`Общий (${
                          appSettings.maxAutoSnapshots === 0
                            ? "без лимита"
                            : appSettings.maxAutoSnapshots
                        })`}
                        className="font-mono-path w-32 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                    <div className="flex items-center gap-2">
                      <span className="text-zinc-400">Кулдаун (мин.):</span>
                      <input
                        type="number"
                        min={0}
                        max={1440}
                        value={policyCooldownInput}
                        onChange={(e) => setPolicyCooldownInput(e.target.value)}
                        placeholder={`Общий (${appSettings.autoBackupCooldownMinutes} мин)`}
                        className="font-mono-path w-32 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={handleSaveGamePolicy}
                      disabled={isSavingPolicy}
                      className="rounded-md bg-indigo-500 px-3 py-1 font-medium text-white hover:bg-indigo-400 disabled:opacity-50"
                    >
                      Применить
                    </button>
                    <button
                      type="button"
                      onClick={handleResetGamePolicy}
                      disabled={isSavingPolicy}
                      className="rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1 text-zinc-300 hover:bg-zinc-800"
                    >
                      Сбросить
                    </button>
                    <button
                      type="button"
                      onClick={() => setShowPolicyBar(false)}
                      className="rounded p-1 text-zinc-500 hover:text-zinc-200"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              )}

              <div className="mt-4 flex items-center gap-1">
                {(
                  [
                    ["snapshots", "Снапшоты", Archive, selectedGame.snapshotCount],
                    ["paths", "Пути сохранений", HardDrive, selectedGame.paths.length],
                    ["configs", "Конфиги", FileCode, null],
                  ] as const
                ).map(([tabKey, label, Icon, badge]) => (
                  <button
                    key={tabKey}
                    type="button"
                    onClick={() => setActiveTab(tabKey)}
                    className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                      activeTab === tabKey
                        ? "bg-zinc-800 text-zinc-100"
                        : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200"
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5" />
                    {label}
                    {badge !== null && (
                      <span className="rounded bg-zinc-950/80 px-1.5 py-0.2 text-[10px] text-zinc-400">
                        {badge}
                      </span>
                    )}
                  </button>
                ))}
              </div>
            </header>

            <div className="flex-1 overflow-y-auto p-6">
              {activeTab === "snapshots" && (
                <SnapshotsPanel
                  game={selectedGame}
                  refreshTrigger={snapshotRefreshTrigger}
                  onGameDataChanged={onRefreshGames}
                  onError={onError}
                />
              )}

              {activeTab === "paths" && (
                <div className="space-y-3">
                  <div className="flex items-center justify-between">
                    <span className="text-xs font-semibold tracking-wide text-zinc-300 uppercase">
                      Отслеживаемые пути ({selectedGame.paths.length})
                    </span>
                    <button
                      type="button"
                      onClick={() => setShowAddPathBar((prev) => !prev)}
                      className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:border-zinc-700 hover:bg-zinc-800"
                    >
                      <Plus className="h-3.5 w-3.5" />
                      Добавить путь
                    </button>
                  </div>

                  {showAddPathBar && (
                    <div className="rounded-lg border border-zinc-800 bg-zinc-900/50 p-3.5">
                      <div className="flex flex-wrap items-center gap-2">
                        <input
                          type="text"
                          value={newPathValue}
                          onChange={(e) => setNewPathValue(e.target.value)}
                          placeholder="Путь к папке или файлу конфига..."
                          className="font-mono-path min-w-[240px] flex-1 rounded-md border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
                        />
                        <select
                          value={newPathCategory}
                          onChange={(e) => setNewPathCategory(e.target.value)}
                          className="rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-200 focus:border-indigo-500 focus:outline-none"
                        >
                          <option value="save">Сохранения</option>
                          <option value="config">Конфиги</option>
                          <option value="mixed">Смешанный</option>
                        </select>
                        <button
                          type="button"
                          onClick={handlePickPathFolder}
                          className="inline-flex items-center gap-1 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-900"
                        >
                          <FolderPlus className="h-3.5 w-3.5" />
                          Папка
                        </button>
                        <button
                          type="button"
                          onClick={handlePickPathFile}
                          className="inline-flex items-center gap-1 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-900"
                        >
                          <FilePlus className="h-3.5 w-3.5" />
                          Файл
                        </button>
                        <button
                          type="button"
                          onClick={handleSubmitNewPath}
                          disabled={isAddingPath || !newPathValue.trim()}
                          className="inline-flex items-center gap-1.5 rounded-md bg-indigo-500 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-400 disabled:opacity-50"
                        >
                          {isAddingPath && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                          Сохранить
                        </button>
                        <button
                          type="button"
                          onClick={() => setShowAddPathBar(false)}
                          className="rounded-md p-1 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200"
                        >
                          <X className="h-4 w-4" />
                        </button>
                      </div>
                    </div>
                  )}

                  <div className="space-y-2.5">
                    {selectedGame.paths.map((record) => (
                      <div
                        key={record.id}
                        className="rounded-lg border border-zinc-800/80 bg-zinc-900/40 p-4"
                      >
                        <div className="flex items-center justify-between gap-4">
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2">
                              <span className="rounded border border-zinc-800 bg-zinc-900 px-2 py-0.5 text-[11px] text-zinc-300">
                                {categoryLabel(record.category)}
                              </span>
                              <span
                                className={`rounded px-2 py-0.5 text-[11px] font-medium ${
                                  record.existsOnDisk
                                    ? "bg-emerald-500/10 text-emerald-400"
                                    : "bg-red-500/10 text-red-400"
                                }`}
                              >
                                {record.existsOnDisk ? "Доступен" : "Не найден на диске"}
                              </span>
                              <span className="text-[11px] text-zinc-500">
                                {record.pathType === "file" ? "Файл" : "Папка"}
                              </span>
                            </div>
                            <div
                              className="font-mono-path mt-2 truncate text-xs text-zinc-200"
                              title={record.path}
                            >
                              {record.path}
                            </div>
                            <div className="mt-1.5 flex items-center gap-4 text-[11px] text-zinc-500">
                              <span className="font-mono-path">
                                {formatBytes(record.sizeBytes)}
                              </span>
                              <span>
                                Последнее изменение: {formatDateTime(record.lastModified)}
                              </span>
                            </div>
                          </div>

                          <div className="flex shrink-0 items-center gap-1.5">
                            <button
                              type="button"
                              onClick={() => handleOpenPath(record.path)}
                              disabled={!record.existsOnDisk}
                              className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-300 transition-colors hover:border-zinc-700 hover:bg-zinc-800 hover:text-zinc-100 disabled:cursor-not-allowed disabled:opacity-40"
                            >
                              <FolderOpen className="h-3.5 w-3.5" />
                              Открыть
                            </button>
                            {selectedGame.paths.length > 1 && (
                              <button
                                type="button"
                                onClick={() =>
                                  setConfirmRemovePathId(
                                    confirmRemovePathId === record.id ? null : record.id
                                  )
                                }
                                title="Убрать путь из отслеживания"
                                className="rounded-md border border-zinc-800 bg-zinc-950 p-1.5 text-zinc-500 hover:border-red-500/40 hover:text-red-400"
                              >
                                <Trash2 className="h-3.5 w-3.5" />
                              </button>
                            )}
                          </div>
                        </div>

                        {confirmRemovePathId === record.id && (
                          <div className="mt-3 flex items-center justify-between gap-2 rounded-md border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs">
                            <span className="text-red-200">
                              Убрать этот путь из профиля игры? Файлы на диске не удалятся.
                            </span>
                            <div className="flex items-center gap-1.5">
                              <button
                                type="button"
                                onClick={async () => {
                                  setConfirmRemovePathId(null);
                                  await onRemoveGamePath(selectedGame.id, record.id);
                                }}
                                className="rounded bg-red-500 px-2.5 py-1 font-medium text-white hover:bg-red-400"
                              >
                                Убрать
                              </button>
                              <button
                                type="button"
                                onClick={() => setConfirmRemovePathId(null)}
                                className="rounded px-2 py-1 text-zinc-300 hover:bg-zinc-800"
                              >
                                Отмена
                              </button>
                            </div>
                          </div>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {activeTab === "configs" && (
                <ConfigEditorPanel
                  game={selectedGame}
                  onConfigSaved={onRefreshGames}
                  onError={onError}
                />
              )}
            </div>
          </>
        ) : (
          <div className="flex flex-1 items-center justify-center text-sm text-zinc-500">
            Выберите игру на левой панели
          </div>
        )}
      </main>

      <AddCustomGameModal
        isOpen={isAddGameOpen}
        onClose={() => setIsAddGameOpen(false)}
        onSubmit={onAddCustomGame}
        onError={onError}
      />
    </div>
  );
}
