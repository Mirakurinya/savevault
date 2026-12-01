import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Archive,
  Check,
  Clock,
  FolderOpen,
  Hash,
  Loader2,
  Pencil,
  Pin,
  PinOff,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldAlert,
  Tag,
  Trash2,
  X,
} from "lucide-react";
import {
  checkGameChanges,
  createSnapshot,
  deleteSnapshot,
  extractErrorMessage,
  listSnapshots,
  openPathInExplorer,
  restoreSnapshot,
  toggleSnapshotPinned,
  updateSnapshotMetadata,
} from "../api/tauri";
import type { GameChangeStatus, GameWithPaths, SnapshotRecord } from "../types";
import {
  formatBytes,
  formatDateTime,
  formatRelativeTime,
  tagLabel,
} from "../utils/format";

interface SnapshotsPanelProps {
  game: GameWithPaths;
  refreshTrigger: number;
  onGameDataChanged: () => Promise<void>;
  onError: (message: string) => void;
}

interface NoticeBanner {
  kind: "success" | "info";
  text: string;
}

type HistoryFilter = "all" | "pinned";

const PRESET_TAGS = [
  { value: "manual", label: "Ручной" },
  { value: "milestone", label: "Чекпоинт" },
  { value: "before-mod", label: "Перед модом" },
  { value: "clean", label: "Чистый" },
] as const;

function tagBadgeClasses(tag: string): string {
  switch (tag) {
    case "pre-restore":
      return "border-amber-500/30 bg-amber-500/15 text-amber-300";
    case "pre-config":
      return "border-cyan-500/30 bg-cyan-500/15 text-cyan-300";
    case "auto":
      return "border-emerald-500/30 bg-emerald-500/15 text-emerald-300";
    case "manual":
      return "border-indigo-500/30 bg-indigo-500/15 text-indigo-300";
    case "milestone":
      return "border-sky-500/30 bg-sky-500/15 text-sky-300";
    case "before-mod":
      return "border-violet-500/30 bg-violet-500/15 text-violet-300";
    case "clean":
      return "border-teal-500/30 bg-teal-500/15 text-teal-300";
    default:
      return "border-zinc-700 bg-zinc-800 text-zinc-300";
  }
}

export function SnapshotsPanel({
  game,
  refreshTrigger,
  onGameDataChanged,
  onError,
}: SnapshotsPanelProps) {
  const [snapshots, setSnapshots] = useState<SnapshotRecord[]>([]);
  const [changeStatus, setChangeStatus] = useState<GameChangeStatus | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [isCheckingChanges, setIsCheckingChanges] = useState(false);
  const [isCreating, setIsCreating] = useState(false);
  const [busySnapshotId, setBusySnapshotId] = useState<number | null>(null);

  const [selectedTag, setSelectedTag] = useState<string>("manual");
  const [customTag, setCustomTag] = useState<string>("");
  const [note, setNote] = useState<string>("");
  const [filterQuery, setFilterQuery] = useState<string>("");
  const [historyFilter, setHistoryFilter] = useState<HistoryFilter>("all");
  const [notice, setNotice] = useState<NoticeBanner | null>(null);

  const [confirmRestoreId, setConfirmRestoreId] = useState<number | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<number | null>(null);

  const [editingId, setEditingId] = useState<number | null>(null);
  const [editTag, setEditTag] = useState<string>("");
  const [editNote, setEditNote] = useState<string>("");

  const loadSnapshotData = useCallback(
    async (gameId: number, silent: boolean) => {
      if (!silent) {
        setIsLoading(true);
      }
      setIsCheckingChanges(true);
      try {
        const [items, status] = await Promise.all([
          listSnapshots(gameId),
          checkGameChanges(gameId),
        ]);
        setSnapshots(items);
        setChangeStatus(status);
      } catch (err) {
        onError(extractErrorMessage(err));
      } finally {
        setIsLoading(false);
        setIsCheckingChanges(false);
      }
    },
    [onError]
  );

  useEffect(() => {
    setConfirmRestoreId(null);
    setConfirmDeleteId(null);
    setEditingId(null);
    setNotice(null);
    setFilterQuery("");
    setHistoryFilter("all");
    loadSnapshotData(game.id, false);
  }, [game.id, loadSnapshotData]);

  useEffect(() => {
    if (refreshTrigger > 0) {
      loadSnapshotData(game.id, true);
    }
  }, [refreshTrigger, game.id, loadSnapshotData]);

  const effectiveTag = customTag.trim().length > 0 ? customTag.trim() : selectedTag;

  const handleCreateSnapshot = async () => {
    setNotice(null);
    setIsCreating(true);
    try {
      const result = await createSnapshot(game.id, effectiveTag, note);
      if (result.created) {
        setNote("");
        setCustomTag("");
        setNotice({
          kind: "success",
          text: `${result.message} Архив: ${formatBytes(result.snapshot.sizeBytes)}.`,
        });
      } else {
        setNotice({
          kind: "info",
          text: result.message,
        });
      }
      await Promise.all([loadSnapshotData(game.id, true), onGameDataChanged()]);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsCreating(false);
    }
  };

  const handleRestoreSnapshot = async (snapshotId: number) => {
    setNotice(null);
    setConfirmRestoreId(null);
    setBusySnapshotId(snapshotId);
    try {
      const result = await restoreSnapshot(game.id, snapshotId);
      setNotice({
        kind: "success",
        text: result.message,
      });
      await Promise.all([loadSnapshotData(game.id, true), onGameDataChanged()]);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setBusySnapshotId(null);
    }
  };

  const handleDeleteSnapshot = async (snapshotId: number) => {
    setNotice(null);
    setConfirmDeleteId(null);
    setBusySnapshotId(snapshotId);
    try {
      await deleteSnapshot(snapshotId);
      setNotice({
        kind: "info",
        text: "Снапшот удален. Оригинальные сохранения игры не затронуты.",
      });
      await Promise.all([loadSnapshotData(game.id, true), onGameDataChanged()]);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setBusySnapshotId(null);
    }
  };

  const handleTogglePin = async (snap: SnapshotRecord) => {
    setNotice(null);
    setConfirmDeleteId(null);
    setBusySnapshotId(snap.id);
    try {
      const updated = await toggleSnapshotPinned(snap.id, !snap.pinned);
      setSnapshots((prev) => {
        const mapped = prev.map((s) => (s.id === snap.id ? updated : s));
        return [...mapped].sort((a, b) => {
          if (a.pinned !== b.pinned) {
            return a.pinned ? -1 : 1;
          }
          if (b.createdAt !== a.createdAt) {
            return b.createdAt - a.createdAt;
          }
          return b.id - a.id;
        });
      });
      setNotice({
        kind: "info",
        text: updated.pinned
          ? "Точка сохранения закреплена — защищена от авторотации и случайного удаления."
          : "Закрепление снято.",
      });
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setBusySnapshotId(null);
    }
  };

  const startEditing = (snap: SnapshotRecord) => {
    setConfirmDeleteId(null);
    setConfirmRestoreId(null);
    setEditingId(snap.id);
    setEditTag(snap.tag);
    setEditNote(snap.note);
  };

  const handleSaveMetadata = async (snapshotId: number) => {
    setBusySnapshotId(snapshotId);
    try {
      const updated = await updateSnapshotMetadata(snapshotId, editTag, editNote);
      setSnapshots((prev) => prev.map((s) => (s.id === snapshotId ? updated : s)));
      setEditingId(null);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setBusySnapshotId(null);
    }
  };

  const handleOpenArchive = async (archivePath: string) => {
    try {
      await openPathInExplorer(archivePath);
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const pinnedCount = useMemo(
    () => snapshots.filter((s) => s.pinned).length,
    [snapshots]
  );

  const filteredSnapshots = useMemo(() => {
    const q = filterQuery.trim().toLowerCase();
    return snapshots.filter((s) => {
      if (historyFilter === "pinned" && !s.pinned) {
        return false;
      }
      if (!q) {
        return true;
      }
      return (
        s.note.toLowerCase().includes(q) ||
        s.tag.toLowerCase().includes(q) ||
        tagLabel(s.tag).toLowerCase().includes(q) ||
        s.contentHash.toLowerCase().includes(q)
      );
    });
  }, [snapshots, filterQuery, historyFilter]);

  const totalArchiveSize = useMemo(
    () => snapshots.reduce((sum, s) => sum + s.sizeBytes, 0),
    [snapshots]
  );

  return (
    <div className="space-y-5">
      <section className="rounded-lg border border-zinc-800/80 bg-zinc-900/40 p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <h3 className="text-xs font-semibold tracking-wide text-zinc-200 uppercase">
              Новый снапшот
            </h3>
            {changeStatus && (
              <span
                className={`inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium ${
                  changeStatus.hasChanges
                    ? "border-amber-500/30 bg-amber-500/10 text-amber-300"
                    : changeStatus.hasSnapshots
                      ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                      : "border-zinc-700 bg-zinc-800/70 text-zinc-400"
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    changeStatus.hasChanges
                      ? "bg-amber-400"
                      : changeStatus.hasSnapshots
                        ? "bg-emerald-400"
                        : "bg-zinc-500"
                  }`}
                />
                {changeStatus.hasChanges
                  ? changeStatus.hasSnapshots
                    ? "Есть несохраненные изменения"
                    : "Готово к первому бэкапу"
                  : changeStatus.hasSnapshots
                    ? "Совпадает с последним снапшотом"
                    : "Нет файлов"}
              </span>
            )}
          </div>

          <button
            type="button"
            onClick={() => loadSnapshotData(game.id, true)}
            disabled={isCheckingChanges}
            title="Перепроверить SHA-256 файлов на диске"
            className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1 text-[11px] text-zinc-400 transition-colors hover:border-zinc-700 hover:text-zinc-200 disabled:opacity-50"
          >
            <RefreshCw
              className={`h-3 w-3 ${isCheckingChanges ? "animate-spin" : ""}`}
            />
            Проверить изменения
          </button>
        </div>

        <div className="mt-3.5 flex flex-wrap items-center gap-2">
          <div className="flex flex-wrap items-center gap-1">
            {PRESET_TAGS.map((preset) => {
              const isSelected =
                customTag.trim().length === 0 && selectedTag === preset.value;
              return (
                <button
                  key={preset.value}
                  type="button"
                  onClick={() => {
                    setSelectedTag(preset.value);
                    setCustomTag("");
                  }}
                  className={`rounded-md border px-2.5 py-1 text-xs font-medium transition-colors ${
                    isSelected
                      ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-200"
                      : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                  }`}
                >
                  {preset.label}
                </button>
              );
            })}
          </div>

          <div className="relative w-40">
            <Tag className="pointer-events-none absolute top-1/2 left-2.5 h-3 w-3 -translate-y-1/2 text-zinc-500" />
            <input
              type="text"
              value={customTag}
              onChange={(e) => setCustomTag(e.target.value)}
              maxLength={48}
              placeholder="Свой тег..."
              className="w-full rounded-md border border-zinc-800 bg-zinc-950 py-1 pr-2.5 pl-7 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
            />
          </div>
        </div>

        <div className="mt-3 flex flex-wrap items-center gap-2">
          <input
            type="text"
            value={note}
            onChange={(e) => setNote(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !isCreating) {
                handleCreateSnapshot();
              }
            }}
            placeholder="Заметка к снапшоту (например: перед финальным боссом, акт 2)..."
            className="min-w-[240px] flex-1 rounded-md border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
          />
          <button
            type="button"
            onClick={handleCreateSnapshot}
            disabled={isCreating || busySnapshotId !== null}
            className="inline-flex items-center gap-2 rounded-md bg-indigo-500 px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-indigo-400 disabled:cursor-not-allowed disabled:opacity-50"
          >
            {isCreating ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Plus className="h-3.5 w-3.5" />
            )}
            {isCreating ? "Архивация..." : "Создать снапшот"}
          </button>
        </div>

        {notice && (
          <div
            className={`mt-3 flex items-center justify-between gap-2 rounded-md border px-3 py-2 text-xs ${
              notice.kind === "success"
                ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-200"
                : "border-zinc-700 bg-zinc-900 text-zinc-300"
            }`}
          >
            <span>{notice.text}</span>
            <button
              type="button"
              onClick={() => setNotice(null)}
              className="rounded p-0.5 opacity-70 hover:opacity-100"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}
      </section>

      <section>
        <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-3">
            <h3 className="text-xs font-semibold tracking-wide text-zinc-300 uppercase">
              История снапшотов ({snapshots.length})
            </h3>
            {snapshots.length > 0 && (
              <span className="font-mono-path text-[11px] text-zinc-500">
                Архивы: {formatBytes(totalArchiveSize)}
              </span>
            )}
            {pinnedCount > 0 && (
              <div className="flex items-center rounded-md border border-zinc-800 bg-zinc-900/80 p-0.5 text-[11px]">
                <button
                  type="button"
                  onClick={() => setHistoryFilter("all")}
                  className={`rounded px-2 py-0.5 transition-colors ${
                    historyFilter === "all"
                      ? "bg-zinc-800 text-zinc-100"
                      : "text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  Все ({snapshots.length})
                </button>
                <button
                  type="button"
                  onClick={() => setHistoryFilter("pinned")}
                  className={`inline-flex items-center gap-1 rounded px-2 py-0.5 transition-colors ${
                    historyFilter === "pinned"
                      ? "bg-zinc-800 text-indigo-300"
                      : "text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  <Pin className="h-3 w-3" />
                  Закрепленные ({pinnedCount})
                </button>
              </div>
            )}
          </div>

          {snapshots.length > 2 && (
            <div className="relative w-60">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-zinc-500" />
              <input
                type="text"
                value={filterQuery}
                onChange={(e) => setFilterQuery(e.target.value)}
                placeholder="Поиск по тегу или заметке..."
                className="w-full rounded-md border border-zinc-800 bg-zinc-900 py-1 pr-2.5 pl-8 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
              />
            </div>
          )}
        </div>

        {isLoading ? (
          <div className="flex h-40 items-center justify-center rounded-lg border border-zinc-800/80 bg-zinc-900/20 text-xs text-zinc-500">
            <Loader2 className="mr-2 h-4 w-4 animate-spin text-indigo-400" />
            Загрузка истории снапшотов...
          </div>
        ) : snapshots.length === 0 ? (
          <div className="rounded-xl border border-dashed border-zinc-800 bg-zinc-900/20 p-10 text-center">
            <Archive className="mx-auto h-6 w-6 text-zinc-500" />
            <h4 className="mt-3 text-sm font-medium text-zinc-200">
              Снапшотов пока нет
            </h4>
            <p className="mx-auto mt-1.5 max-w-md text-xs leading-relaxed text-zinc-500">
              Создайте первый снапшот, чтобы зафиксировать текущее состояние сохранений в .zip.
              При повторном запуске без изменений SHA-256 дубликаты не создаются.
            </p>
          </div>
        ) : filteredSnapshots.length === 0 ? (
          <div className="rounded-lg border border-dashed border-zinc-800 p-8 text-center text-xs text-zinc-500">
            По фильтру ничего не найдено
          </div>
        ) : (
          <div className="space-y-2.5">
            {filteredSnapshots.map((snap) => {
              const isBusy = busySnapshotId === snap.id;
              const isCurrentState =
                changeStatus !== null &&
                changeStatus.currentHash === snap.contentHash;
              const isEditing = editingId === snap.id;
              const isConfirmingRestore = confirmRestoreId === snap.id;
              const isConfirmingDelete = confirmDeleteId === snap.id;

              return (
                <div
                  key={snap.id}
                  className={`rounded-lg border transition-colors ${
                    snap.pinned
                      ? "border-indigo-500/40 bg-zinc-900/65"
                      : isCurrentState
                        ? "border-emerald-500/30 bg-zinc-900/60"
                        : "border-zinc-800/80 bg-zinc-900/35 hover:border-zinc-700/80"
                  }`}
                >
                  <div className="p-4">
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          {snap.pinned && (
                            <span className="inline-flex items-center gap-1 rounded border border-indigo-500/40 bg-indigo-500/15 px-1.5 py-0.5 text-[10px] font-medium text-indigo-300">
                              <Pin className="h-2.5 w-2.5" />
                              Закреплен
                            </span>
                          )}
                          <span
                            className={`rounded border px-2 py-0.5 text-[11px] font-medium ${tagBadgeClasses(
                              snap.tag
                            )}`}
                          >
                            {tagLabel(snap.tag)}
                          </span>
                          {isCurrentState && (
                            <span className="rounded border border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0.5 text-[10px] font-medium text-emerald-300">
                              Текущее на диске
                            </span>
                          )}
                          <span
                            className="flex items-center gap-1 text-xs text-zinc-300"
                            title={formatDateTime(snap.createdAt)}
                          >
                            <Clock className="h-3 w-3 text-zinc-500" />
                            {formatDateTime(snap.createdAt)}
                          </span>
                          <span className="text-[11px] text-zinc-500">
                            ({formatRelativeTime(snap.createdAt)})
                          </span>
                        </div>

                        {isEditing ? (
                          <div className="mt-2.5 flex flex-wrap items-center gap-2">
                            <input
                              type="text"
                              value={editTag}
                              onChange={(e) => setEditTag(e.target.value)}
                              maxLength={48}
                              placeholder="Тег"
                              className="w-36 rounded-md border border-zinc-700 bg-zinc-950 px-2.5 py-1 text-xs text-zinc-100 focus:border-indigo-500 focus:outline-none"
                            />
                            <input
                              type="text"
                              value={editNote}
                              onChange={(e) => setEditNote(e.target.value)}
                              onKeyDown={(e) => {
                                if (e.key === "Enter") {
                                  handleSaveMetadata(snap.id);
                                }
                              }}
                              placeholder="Комментарий..."
                              className="min-w-[200px] flex-1 rounded-md border border-zinc-700 bg-zinc-950 px-2.5 py-1 text-xs text-zinc-100 focus:border-indigo-500 focus:outline-none"
                            />
                            <button
                              type="button"
                              onClick={() => handleSaveMetadata(snap.id)}
                              disabled={isBusy}
                              className="inline-flex items-center gap-1 rounded-md bg-indigo-500 px-2.5 py-1 text-xs font-medium text-white hover:bg-indigo-400"
                            >
                              <Check className="h-3 w-3" />
                              Сохранить
                            </button>
                            <button
                              type="button"
                              onClick={() => setEditingId(null)}
                              className="rounded-md border border-zinc-800 px-2 py-1 text-xs text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
                            >
                              Отмена
                            </button>
                          </div>
                        ) : (
                          <div className="mt-2 flex items-center gap-2">
                            <p
                              className={`text-xs ${
                                snap.note ? "text-zinc-200" : "text-zinc-500 italic"
                              }`}
                            >
                              {snap.note || "Без заметки"}
                            </p>
                            <button
                              type="button"
                              onClick={() => startEditing(snap)}
                              title="Изменить тег или заметку"
                              className="rounded p-1 text-zinc-500 transition-colors hover:bg-zinc-800 hover:text-zinc-300"
                            >
                              <Pencil className="h-3 w-3" />
                            </button>
                          </div>
                        )}

                        <div className="mt-2 flex flex-wrap items-center gap-4 text-[11px] text-zinc-500">
                          <span className="font-mono-path text-zinc-300">
                            {formatBytes(snap.sizeBytes)}
                          </span>
                          <span>Файлов: {snap.fileCount}</span>
                          <span
                            className="font-mono-path inline-flex items-center gap-1"
                            title={`SHA-256: ${snap.contentHash}`}
                          >
                            <Hash className="h-3 w-3 text-zinc-600" />
                            {snap.contentHash.slice(0, 12)}
                          </span>
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => handleTogglePin(snap)}
                          disabled={isBusy || isCreating}
                          title={
                            snap.pinned
                              ? "Снять закрепление"
                              : "Закрепить важную точку сохранения (защита от авторотации и удаления)"
                          }
                          className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1.5 text-xs transition-colors disabled:opacity-50 ${
                            snap.pinned
                              ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-200 hover:bg-indigo-500/25"
                              : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                          }`}
                        >
                          {snap.pinned ? (
                            <>
                              <PinOff className="h-3.5 w-3.5" />
                              Открепить
                            </>
                          ) : (
                            <>
                              <Pin className="h-3.5 w-3.5" />
                              Закрепить
                            </>
                          )}
                        </button>

                        <button
                          type="button"
                          onClick={() => handleOpenArchive(snap.archivePath)}
                          title="Показать архив в проводнике"
                          className="rounded-md border border-zinc-800 bg-zinc-950 p-1.5 text-zinc-400 transition-colors hover:border-zinc-700 hover:text-zinc-200"
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                        </button>

                        <button
                          type="button"
                          onClick={() => {
                            setConfirmDeleteId(null);
                            setEditingId(null);
                            setConfirmRestoreId(isConfirmingRestore ? null : snap.id);
                          }}
                          disabled={isBusy || isCreating}
                          className="inline-flex items-center gap-1.5 rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs font-medium text-zinc-200 transition-colors hover:border-indigo-500/50 hover:bg-indigo-500/15 hover:text-indigo-200 disabled:opacity-50"
                        >
                          {isBusy ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <RotateCcw className="h-3.5 w-3.5" />
                          )}
                          Восстановить
                        </button>

                        <button
                          type="button"
                          onClick={() => {
                            setConfirmRestoreId(null);
                            setEditingId(null);
                            setConfirmDeleteId(isConfirmingDelete ? null : snap.id);
                          }}
                          disabled={isBusy || isCreating || snap.pinned}
                          title={
                            snap.pinned
                              ? "Закрепленный снапшот защищен от удаления. Сначала снимите закрепление."
                              : "Удалить архив снапшота"
                          }
                          className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-400 transition-colors hover:border-red-500/40 hover:text-red-400 disabled:cursor-not-allowed disabled:opacity-35"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                          Удалить
                        </button>
                      </div>
                    </div>

                    {isConfirmingRestore && (
                      <div className="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-md border border-amber-500/30 bg-amber-500/10 px-3.5 py-2.5 text-xs">
                        <div className="flex items-start gap-2 text-amber-200">
                          <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
                          <span>
                            Текущие сохранения будут автоматически упакованы в новый бэкап
                            («Перед откатом»), после чего файлы на диске будут восстановлены из
                            этой версии.
                          </span>
                        </div>
                        <div className="flex shrink-0 items-center gap-2">
                          <button
                            type="button"
                            onClick={() => handleRestoreSnapshot(snap.id)}
                            className="rounded-md bg-amber-500 px-3 py-1.5 font-medium text-zinc-950 transition-colors hover:bg-amber-400"
                          >
                            Подтвердить откат
                          </button>
                          <button
                            type="button"
                            onClick={() => setConfirmRestoreId(null)}
                            className="rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-zinc-300 hover:bg-zinc-800"
                          >
                            Отмена
                          </button>
                        </div>
                      </div>
                    )}

                    {isConfirmingDelete && (
                      <div className="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-md border border-red-500/30 bg-red-500/10 px-3.5 py-2.5 text-xs">
                        <span className="text-red-200">
                          Удалить архив снапшота? Оригинальные файлы игры на диске останутся
                          нетронутыми.
                        </span>
                        <div className="flex shrink-0 items-center gap-2">
                          <button
                            type="button"
                            onClick={() => handleDeleteSnapshot(snap.id)}
                            className="rounded-md bg-red-500 px-3 py-1.5 font-medium text-white transition-colors hover:bg-red-400"
                          >
                            Удалить архив
                          </button>
                          <button
                            type="button"
                            onClick={() => setConfirmDeleteId(null)}
                            className="rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-zinc-300 hover:bg-zinc-800"
                          >
                            Отмена
                          </button>
                        </div>
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
