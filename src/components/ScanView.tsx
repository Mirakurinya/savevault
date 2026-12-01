import { useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  ChevronDown,
  ChevronRight,
  Clock,
  Database,
  FolderOpen,
  FolderPlus,
  HardDrive,
  Loader2,
  RefreshCw,
  Search,
  Settings,
  Sparkles,
  X,
} from "lucide-react";
import {
  extractErrorMessage,
  inspectCustomPath,
  openPathInExplorer,
  pickFolderDialog,
} from "../api/tauri";
import type {
  DiscoveredGame,
  ImportGameRequest,
  ManifestStatus,
  ScanProgress,
  ScanResult,
} from "../types";
import {
  categoryLabel,
  formatBytes,
  formatDateTime,
  formatDuration,
  formatRelativeTime,
  sourceLabel,
} from "../utils/format";

interface ScanViewProps {
  hasTrackedGames: boolean;
  manifestStatus: ManifestStatus | null;
  scanResult: ScanResult | null;
  isScanning: boolean;
  progress: ScanProgress | null;
  isImporting: boolean;
  onStartScan: (refreshManifest: boolean) => Promise<void>;
  onImportSelected: (games: ImportGameRequest[]) => Promise<void>;
  onOpenSettings: () => void;
  onBackToLibrary: () => void;
  onError: (message: string) => void;
}

type SourceFilter = "all" | "manifest" | "steam" | "emulator" | "heuristic" | "manual";

export function ScanView({
  hasTrackedGames,
  manifestStatus,
  scanResult,
  isScanning,
  progress,
  isImporting,
  onStartScan,
  onImportSelected,
  onOpenSettings,
  onBackToLibrary,
  onError,
}: ScanViewProps) {
  const [refreshManifest, setRefreshManifest] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>("all");
  const [manualGames, setManualGames] = useState<DiscoveredGame[]>([]);
  const [deselectedIds, setDeselectedIds] = useState<Set<string>>(new Set());
  const [explicitlySelectedIds, setExplicitlySelectedIds] = useState<Set<string>>(
    new Set()
  );
  const [expandedIds, setExpandedIds] = useState<Set<string>>(new Set());

  const [showManualForm, setShowManualForm] = useState(false);
  const [manualPath, setManualPath] = useState("");
  const [manualName, setManualName] = useState("");
  const [isInspectingManual, setIsInspectingManual] = useState(false);

  const allGames = useMemo(() => {
    const discovered = scanResult?.games ?? [];
    const combined = [...manualGames, ...discovered];
    return combined.sort((a, b) => {
      if (b.lastModified !== a.lastModified) {
        return b.lastModified - a.lastModified;
      }
      return a.name.localeCompare(b.name, "ru");
    });
  }, [manualGames, scanResult]);

  const isGameSelected = (game: DiscoveredGame): boolean => {
    if (deselectedIds.has(game.id)) {
      return false;
    }
    if (explicitlySelectedIds.has(game.id)) {
      return true;
    }
    return !game.alreadyTracked;
  };

  const toggleSelection = (game: DiscoveredGame) => {
    const currentlySelected = isGameSelected(game);
    const nextDeselected = new Set(deselectedIds);
    const nextExplicit = new Set(explicitlySelectedIds);

    if (currentlySelected) {
      nextDeselected.add(game.id);
      nextExplicit.delete(game.id);
    } else {
      nextDeselected.delete(game.id);
      nextExplicit.add(game.id);
    }

    setDeselectedIds(nextDeselected);
    setExplicitlySelectedIds(nextExplicit);
  };

  const filteredGames = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return allGames.filter((game) => {
      if (sourceFilter !== "all" && game.source !== sourceFilter) {
        return false;
      }
      if (!q) {
        return true;
      }
      if (game.name.toLowerCase().includes(q)) {
        return true;
      }
      return game.paths.some((p) => p.path.toLowerCase().includes(q));
    });
  }, [allGames, searchQuery, sourceFilter]);

  const selectedGames = useMemo(
    () => allGames.filter((g) => isGameSelected(g)),
    [allGames, deselectedIds, explicitlySelectedIds]
  );

  const selectedTotalSize = useMemo(
    () => selectedGames.reduce((acc, g) => acc + g.totalSizeBytes, 0),
    [selectedGames]
  );

  const handleSelectAllFiltered = () => {
    const nextDeselected = new Set(deselectedIds);
    const nextExplicit = new Set(explicitlySelectedIds);
    for (const game of filteredGames) {
      nextDeselected.delete(game.id);
      nextExplicit.add(game.id);
    }
    setDeselectedIds(nextDeselected);
    setExplicitlySelectedIds(nextExplicit);
  };

  const handleDeselectAllFiltered = () => {
    const nextDeselected = new Set(deselectedIds);
    const nextExplicit = new Set(explicitlySelectedIds);
    for (const game of filteredGames) {
      nextDeselected.add(game.id);
      nextExplicit.delete(game.id);
    }
    setDeselectedIds(nextDeselected);
    setExplicitlySelectedIds(nextExplicit);
  };

  const handleRunScan = async () => {
    setDeselectedIds(new Set());
    setExplicitlySelectedIds(new Set());
    await onStartScan(refreshManifest);
  };

  const handleBrowseFolder = async () => {
    try {
      const picked = await pickFolderDialog();
      if (picked) {
        setManualPath(picked);
        if (!manualName.trim()) {
          const segments = picked.replace(/[\\/]+$/, "").split(/[\\/]/);
          const tail = segments[segments.length - 1];
          if (tail) {
            setManualName(tail);
          }
        }
      }
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const handleAddManualPath = async () => {
    if (!manualPath.trim()) {
      onError("Укажите путь к папке сохранения");
      return;
    }
    setIsInspectingManual(true);
    try {
      const inspected = await inspectCustomPath(manualPath, manualName);
      setManualGames((prev) => {
        const filtered = prev.filter((item) => item.id !== inspected.id);
        return [inspected, ...filtered];
      });
      setExplicitlySelectedIds((prev) => {
        const next = new Set(prev);
        next.add(inspected.id);
        return next;
      });
      setDeselectedIds((prev) => {
        const next = new Set(prev);
        next.delete(inspected.id);
        return next;
      });
      setManualPath("");
      setManualName("");
      setShowManualForm(false);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsInspectingManual(false);
    }
  };

  const handleConfirmImport = async () => {
    if (selectedGames.length === 0) {
      return;
    }
    const payload: ImportGameRequest[] = selectedGames.map((game) => ({
      name: game.name,
      steamAppid: game.steamAppid,
      source: game.source,
      totalSizeBytes: game.totalSizeBytes,
      lastModified: game.lastModified > 0 ? game.lastModified : null,
      paths: game.paths.map((p) => ({
        path: p.path,
        pathType: p.pathType,
        category: p.category,
        sizeBytes: p.sizeBytes,
        lastModified: p.lastModified > 0 ? p.lastModified : null,
      })),
    }));
    await onImportSelected(payload);
  };

  const handleOpenFolder = async (path: string) => {
    try {
      await openPathInExplorer(path);
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const toggleExpand = (id: string) => {
    setExpandedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  };

  const activeManifest = scanResult?.manifestStatus ?? manifestStatus;

  return (
    <div className="flex h-full flex-col bg-zinc-950 text-zinc-100">
      <header className="flex items-center justify-between border-b border-zinc-800/80 px-6 py-4">
        <div className="flex items-center gap-4">
          {hasTrackedGames && (
            <button
              type="button"
              onClick={onBackToLibrary}
              className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-1.5 text-xs font-medium text-zinc-300 transition-colors hover:border-zinc-700 hover:bg-zinc-800 hover:text-zinc-100"
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              К библиотеке
            </button>
          )}
          <div>
            <div className="flex items-center gap-2.5">
              <h1 className="text-base font-semibold tracking-tight text-zinc-100">
                SaveVault
              </h1>
              <span className="rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 text-[11px] font-medium text-zinc-400">
                Поиск сохранений
              </span>
            </div>
            <p className="mt-0.5 text-xs text-zinc-500">
              Автопоиск по манифесту Ludusavi, Steam и системным директориям Windows
            </p>
          </div>
        </div>

        <div className="flex items-center gap-3">
          {activeManifest && (
            <div className="hidden items-center gap-2 rounded-md border border-zinc-800/80 bg-zinc-900/60 px-3 py-1.5 text-xs text-zinc-400 sm:flex">
              <Database className="h-3.5 w-3.5 text-zinc-500" />
              {activeManifest.cached ? (
                <span>
                  Ludusavi: {activeManifest.gameCount.toLocaleString("ru-RU")} игр
                  {activeManifest.updatedAt
                    ? ` · ${formatRelativeTime(activeManifest.updatedAt)}`
                    : ""}
                </span>
              ) : (
                <span>Манифест не кэширован</span>
              )}
            </div>
          )}

          <label className="flex cursor-pointer items-center gap-2 text-xs text-zinc-400 select-none hover:text-zinc-300">
            <input
              type="checkbox"
              checked={refreshManifest}
              onChange={(e) => setRefreshManifest(e.target.checked)}
              disabled={isScanning}
              className="h-3.5 w-3.5 rounded border-zinc-700 bg-zinc-900 accent-indigo-500"
            />
            Обновить манифест
          </label>

          <button
            type="button"
            onClick={handleRunScan}
            disabled={isScanning}
            className="inline-flex items-center gap-2 rounded-md bg-indigo-500 px-3.5 py-1.5 text-xs font-medium text-white transition-colors hover:bg-indigo-400 disabled:cursor-not-allowed disabled:opacity-60"
          >
            {isScanning ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <RefreshCw className="h-3.5 w-3.5" />
            )}
            {isScanning ? "Сканирование..." : "Сканировать ПК"}
          </button>

          <button
            type="button"
            onClick={onOpenSettings}
            title="Настройки приложения"
            className="rounded-md border border-zinc-800 bg-zinc-900 p-1.5 text-zinc-400 transition-colors hover:border-zinc-700 hover:bg-zinc-800 hover:text-zinc-100"
          >
            <Settings className="h-4 w-4" />
          </button>
        </div>
      </header>

      {isScanning && (
        <div className="border-b border-zinc-800/80 bg-zinc-900/40 px-6 py-3.5">
          <div className="flex items-center justify-between text-xs">
            <span className="font-medium text-zinc-200">
              {progress?.message ?? "Подготовка к сканированию..."}
            </span>
            <span className="font-mono-path text-zinc-400">
              {progress ? `${progress.percent}%` : "0%"}
              {progress && progress.discoveredCount > 0
                ? ` · найдено: ${progress.discoveredCount}`
                : ""}
            </span>
          </div>
          <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
            <div
              className="h-full rounded-full bg-indigo-500 transition-all duration-300"
              style={{ width: `${Math.max(4, progress?.percent ?? 5)}%` }}
            />
          </div>
        </div>
      )}

      {activeManifest?.warning && (
        <div className="flex items-center gap-2.5 border-b border-amber-500/20 bg-amber-500/10 px-6 py-2.5 text-xs text-amber-200">
          <AlertTriangle className="h-4 w-4 shrink-0 text-amber-400" />
          <span>{activeManifest.warning}</span>
        </div>
      )}

      {!scanResult && manualGames.length === 0 && !isScanning ? (
        <div className="flex flex-1 flex-col items-center justify-center px-6 py-12">
          <div className="w-full max-w-xl rounded-xl border border-zinc-800/80 bg-zinc-900/40 p-8">
            <div className="flex h-10 w-10 items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900 text-indigo-400">
              <HardDrive className="h-5 w-5" />
            </div>
            <h2 className="mt-4 text-lg font-semibold tracking-tight text-zinc-100">
              Обнаружение игровых сохранений и конфигов
            </h2>
            <p className="mt-2 text-sm leading-relaxed text-zinc-400">
              Приложение проанализирует локальные директории Windows, реестр и библиотеки Steam,
              сопоставит пути с базой Ludusavi и выполнит эвристический поиск неучтенных папок.
              Оригинальные файлы при сканировании не изменяются.
            </p>

            <div className="mt-6 grid grid-cols-1 gap-3 sm:grid-cols-3">
              <div className="rounded-lg border border-zinc-800/80 bg-zinc-950/60 p-3">
                <div className="text-xs font-medium text-zinc-200">Ludusavi Manifest</div>
                <div className="mt-1 text-[11px] leading-relaxed text-zinc-500">
                  Локально кэшируемая база путей сохранений и конфигов с резолвингом плейсхолдеров
                </div>
              </div>
              <div className="rounded-lg border border-zinc-800/80 bg-zinc-950/60 p-3">
                <div className="text-xs font-medium text-zinc-200">Steam и эмуляторы</div>
                <div className="mt-1 text-[11px] leading-relaxed text-zinc-500">
                  Реестр, ACF, userdata, а также RUNE, CODEX, Goldberg, OnlineFix и др.
                </div>
              </div>
              <div className="rounded-lg border border-zinc-800/80 bg-zinc-950/60 p-3">
                <div className="text-xs font-medium text-zinc-200">Эвристика</div>
                <div className="mt-1 text-[11px] leading-relaxed text-zinc-500">
                  My Games, Saved Games и AppData/LocalLow с фильтрацией системных папок
                </div>
              </div>
            </div>

            <div className="mt-6 flex flex-wrap items-center gap-3">
              <button
                type="button"
                onClick={handleRunScan}
                className="inline-flex items-center gap-2 rounded-md bg-indigo-500 px-4 py-2 text-sm font-medium text-white transition-colors hover:bg-indigo-400"
              >
                <Sparkles className="h-4 w-4" />
                Начать сканирование ПК
              </button>
              <button
                type="button"
                onClick={() => setShowManualForm(true)}
                className="inline-flex items-center gap-2 rounded-md border border-zinc-800 bg-zinc-900 px-4 py-2 text-sm font-medium text-zinc-300 transition-colors hover:border-zinc-700 hover:bg-zinc-800 hover:text-zinc-100"
              >
                <FolderPlus className="h-4 w-4" />
                Добавить папку вручную
              </button>
            </div>

            {showManualForm && (
              <div className="mt-5 rounded-lg border border-zinc-800 bg-zinc-950 p-4">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-medium text-zinc-200">
                    Добавить пользовательскую папку
                  </span>
                  <button
                    type="button"
                    onClick={() => setShowManualForm(false)}
                    className="text-zinc-500 hover:text-zinc-300"
                  >
                    <X className="h-4 w-4" />
                  </button>
                </div>
                <div className="mt-3 flex flex-col gap-2.5">
                  <input
                    type="text"
                    value={manualName}
                    onChange={(e) => setManualName(e.target.value)}
                    placeholder="Название игры (необязательно)"
                    className="w-full rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
                  />
                  <div className="flex gap-2">
                    <input
                      type="text"
                      value={manualPath}
                      onChange={(e) => setManualPath(e.target.value)}
                      placeholder="C:\Users\...\Saved Games\GameName"
                      className="font-mono-path flex-1 rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
                    />
                    <button
                      type="button"
                      onClick={handleBrowseFolder}
                      className="rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-300 hover:border-zinc-700 hover:bg-zinc-800"
                    >
                      Обзор
                    </button>
                    <button
                      type="button"
                      onClick={handleAddManualPath}
                      disabled={isInspectingManual}
                      className="rounded-md bg-zinc-100 px-3 py-1.5 text-xs font-medium text-zinc-950 hover:bg-zinc-200 disabled:opacity-60"
                    >
                      {isInspectingManual ? "Проверка..." : "Добавить"}
                    </button>
                  </div>
                </div>
              </div>
            )}
          </div>
        </div>
      ) : (
        <>
          {scanResult && (
            <div className="grid grid-cols-2 gap-3 border-b border-zinc-800/80 bg-zinc-900/20 px-6 py-3 sm:grid-cols-5">
              <div>
                <div className="text-[11px] text-zinc-500">Найдено игр</div>
                <div className="mt-0.5 text-sm font-semibold text-zinc-100">
                  {allGames.length}
                </div>
              </div>
              <div>
                <div className="text-[11px] text-zinc-500">Общий объем</div>
                <div className="font-mono-path mt-0.5 text-sm font-semibold text-zinc-100">
                  {formatBytes(
                    scanResult.stats.totalSizeBytes +
                      manualGames.reduce((acc, g) => acc + g.totalSizeBytes, 0)
                  )}
                </div>
              </div>
              <div>
                <div className="text-[11px] text-zinc-500">Источники</div>
                <div className="mt-0.5 text-xs text-zinc-300">
                  Ludusavi: {scanResult.stats.manifestMatches} · Steam:{" "}
                  {scanResult.stats.steamMatches} · Эмуляторы:{" "}
                  {scanResult.stats.emulatorMatches} · Эвристика:{" "}
                  {scanResult.stats.heuristicMatches}
                </div>
              </div>
              <div>
                <div className="text-[11px] text-zinc-500">Библиотеки Steam</div>
                <div className="mt-0.5 text-xs text-zinc-300">
                  {scanResult.stats.steamDetected
                    ? `Обнаружено (${scanResult.stats.steamLibrariesCount})`
                    : "Не найден"}
                </div>
              </div>
              <div>
                <div className="text-[11px] text-zinc-500">Время сканирования</div>
                <div className="font-mono-path mt-0.5 text-xs text-zinc-300">
                  {formatDuration(scanResult.stats.durationMs)}
                </div>
              </div>
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/80 px-6 py-3">
            <div className="flex flex-1 flex-wrap items-center gap-2">
              <div className="relative min-w-[220px] flex-1 max-w-sm">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-zinc-500" />
                <input
                  type="text"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder="Фильтр по названию или пути..."
                  className="w-full rounded-md border border-zinc-800 bg-zinc-900 py-1.5 pr-3 pl-8 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
                />
              </div>

              <div className="flex items-center rounded-md border border-zinc-800 bg-zinc-900/80 p-0.5 text-xs">
                {(
                  [
                    ["all", "Все"],
                    ["manifest", "Ludusavi"],
                    ["steam", "Steam"],
                    ["emulator", "Эмуляторы"],
                    ["heuristic", "Эвристика"],
                    ["manual", "Вручную"],
                  ] as const
                ).map(([value, label]) => (
                  <button
                    key={value}
                    type="button"
                    onClick={() => setSourceFilter(value)}
                    className={`rounded px-2.5 py-1 text-xs font-medium transition-colors ${
                      sourceFilter === value
                        ? "bg-zinc-800 text-zinc-100"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={handleSelectAllFiltered}
                className="rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-300 transition-colors hover:border-zinc-700 hover:bg-zinc-800"
              >
                Выбрать все
              </button>
              <button
                type="button"
                onClick={handleDeselectAllFiltered}
                className="rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-300 transition-colors hover:border-zinc-700 hover:bg-zinc-800"
              >
                Снять все
              </button>
              <button
                type="button"
                onClick={() => setShowManualForm((prev) => !prev)}
                className="inline-flex items-center gap-1.5 rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs font-medium text-zinc-200 transition-colors hover:bg-zinc-800"
              >
                <FolderPlus className="h-3.5 w-3.5" />
                Добавить папку
              </button>
            </div>
          </div>

          {showManualForm && (
            <div className="border-b border-zinc-800/80 bg-zinc-900/50 px-6 py-3">
              <div className="flex flex-wrap items-center gap-2">
                <input
                  type="text"
                  value={manualName}
                  onChange={(e) => setManualName(e.target.value)}
                  placeholder="Название игры (необязательно)"
                  className="w-56 rounded-md border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
                />
                <input
                  type="text"
                  value={manualPath}
                  onChange={(e) => setManualPath(e.target.value)}
                  placeholder="Путь к папке сохранений (например, C:\Users\...\Saved Games\Game)"
                  className="font-mono-path min-w-[260px] flex-1 rounded-md border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
                />
                <button
                  type="button"
                  onClick={handleBrowseFolder}
                  className="rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-300 hover:border-zinc-700 hover:bg-zinc-800"
                >
                  Обзор...
                </button>
                <button
                  type="button"
                  onClick={handleAddManualPath}
                  disabled={isInspectingManual}
                  className="rounded-md bg-zinc-100 px-3 py-1.5 text-xs font-medium text-zinc-950 hover:bg-zinc-200 disabled:opacity-60"
                >
                  {isInspectingManual ? "Проверка..." : "Добавить в список"}
                </button>
                <button
                  type="button"
                  onClick={() => setShowManualForm(false)}
                  className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-300"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
            </div>
          )}

          <div className="flex-1 overflow-y-auto px-6 py-4">
            {filteredGames.length === 0 ? (
              <div className="flex h-48 flex-col items-center justify-center rounded-lg border border-dashed border-zinc-800 text-center">
                <p className="text-sm text-zinc-400">Ничего не найдено по текущему фильтру</p>
                <p className="mt-1 text-xs text-zinc-600">
                  Попробуйте сбросить поиск или добавить папку с сохранениями вручную
                </p>
              </div>
            ) : (
              <div className="space-y-2.5">
                {filteredGames.map((game) => {
                  const selected = isGameSelected(game);
                  const hasManyPaths = game.paths.length > 2;
                  const isExpanded = expandedIds.has(game.id) || !hasManyPaths;
                  const visiblePaths = isExpanded ? game.paths : game.paths.slice(0, 2);

                  return (
                    <div
                      key={game.id}
                      className={`rounded-lg border transition-colors ${
                        selected
                          ? "border-indigo-500/40 bg-zinc-900/70"
                          : "border-zinc-800/80 bg-zinc-900/30 hover:border-zinc-700/80"
                      }`}
                    >
                      <div className="flex items-start gap-3 p-3.5">
                        <button
                          type="button"
                          onClick={() => toggleSelection(game)}
                          aria-label={`Выбрать ${game.name}`}
                          className={`mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded border transition-colors ${
                            selected
                              ? "border-indigo-500 bg-indigo-500 text-white"
                              : "border-zinc-700 bg-zinc-950 text-transparent hover:border-zinc-500"
                          }`}
                        >
                          <Check className="h-3 w-3 stroke-[2.5]" />
                        </button>

                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex flex-wrap items-center gap-2">
                              <button
                                type="button"
                                onClick={() => toggleSelection(game)}
                                className="text-left text-sm font-medium text-zinc-100 hover:text-white"
                              >
                                {game.name}
                              </button>
                              <span
                                className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${
                                  game.source === "manifest"
                                    ? "bg-indigo-500/15 text-indigo-300"
                                    : game.source === "steam"
                                      ? "bg-sky-500/15 text-sky-300"
                                      : game.source === "emulator"
                                        ? "bg-violet-500/15 text-violet-300"
                                        : game.source === "manual"
                                          ? "bg-emerald-500/15 text-emerald-300"
                                          : "bg-zinc-800 text-zinc-400"
                                }`}
                              >
                                {sourceLabel(game.source)}
                              </span>
                              {game.steamAppid && (
                                <span className="font-mono-path rounded border border-zinc-800 px-1.5 py-0.5 text-[10px] text-zinc-500">
                                  AppID {game.steamAppid}
                                </span>
                              )}
                              {game.alreadyTracked && (
                                <span className="rounded border border-emerald-500/20 bg-emerald-500/10 px-1.5 py-0.5 text-[10px] font-medium text-emerald-400">
                                  Отслеживается
                                </span>
                              )}
                            </div>

                            <div className="flex items-center gap-4 text-xs">
                              <div
                                className="flex items-center gap-1.5 text-zinc-400"
                                title={formatDateTime(game.lastModified)}
                              >
                                <Clock className="h-3.5 w-3.5 text-zinc-500" />
                                <span>{formatRelativeTime(game.lastModified)}</span>
                                <span className="font-mono-path hidden text-[11px] text-zinc-500 md:inline">
                                  ({formatDateTime(game.lastModified)})
                                </span>
                              </div>
                              <div className="font-mono-path text-zinc-200">
                                {formatBytes(game.totalSizeBytes)}
                              </div>
                              <div className="hidden text-zinc-500 sm:block">
                                {game.totalFileCount} ф.
                              </div>
                            </div>
                          </div>

                          <div className="mt-2.5 space-y-1">
                            {visiblePaths.map((p) => (
                              <div
                                key={p.path}
                                className="group flex items-center justify-between gap-2 rounded bg-zinc-950/70 px-2.5 py-1.5 text-[11px]"
                              >
                                <div className="flex min-w-0 items-center gap-2">
                                  <span className="shrink-0 rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 text-[10px] text-zinc-400">
                                    {categoryLabel(p.category)}
                                  </span>
                                  <span
                                    className="font-mono-path truncate text-zinc-400"
                                    title={p.path}
                                  >
                                    {p.path}
                                  </span>
                                </div>
                                <div className="flex shrink-0 items-center gap-2.5">
                                  <span className="font-mono-path text-zinc-500">
                                    {formatBytes(p.sizeBytes)}
                                  </span>
                                  <button
                                    type="button"
                                    onClick={() => handleOpenFolder(p.path)}
                                    title="Открыть в проводнике"
                                    className="rounded p-1 text-zinc-500 opacity-70 transition-colors hover:bg-zinc-800 hover:text-zinc-200 group-hover:opacity-100"
                                  >
                                    <FolderOpen className="h-3.5 w-3.5" />
                                  </button>
                                </div>
                              </div>
                            ))}

                            {hasManyPaths && (
                              <button
                                type="button"
                                onClick={() => toggleExpand(game.id)}
                                className="inline-flex items-center gap-1 pt-1 text-[11px] font-medium text-zinc-400 hover:text-zinc-200"
                              >
                                {isExpanded ? (
                                  <>
                                    <ChevronDown className="h-3.5 w-3.5" />
                                    Скрыть лишние пути
                                  </>
                                ) : (
                                  <>
                                    <ChevronRight className="h-3.5 w-3.5" />
                                    Показать все пути ({game.paths.length})
                                  </>
                                )}
                              </button>
                            )}
                          </div>
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          <footer className="flex items-center justify-between border-t border-zinc-800/80 bg-zinc-950 px-6 py-3.5">
            <div className="text-xs text-zinc-400">
              Выбрано игр:{" "}
              <span className="font-semibold text-zinc-100">{selectedGames.length}</span>
              <span className="mx-2 text-zinc-700">|</span>
              Общий размер:{" "}
              <span className="font-mono-path font-medium text-zinc-200">
                {formatBytes(selectedTotalSize)}
              </span>
            </div>

            <button
              type="button"
              onClick={handleConfirmImport}
              disabled={selectedGames.length === 0 || isImporting}
              className="inline-flex items-center gap-2 rounded-md bg-indigo-500 px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-indigo-400 disabled:cursor-not-allowed disabled:opacity-50"
            >
              {isImporting && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
              {isImporting
                ? "Импорт в базу..."
                : `Импортировать выбранные (${selectedGames.length})`}
            </button>
          </footer>
        </>
      )}
    </div>
  );
}
