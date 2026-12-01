import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowDownToLine,
  CheckCircle2,
  Code2,
  FileCode,
  FolderOpen,
  GitCompareArrows,
  Loader2,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  ShieldCheck,
  Wand2,
  X,
} from "lucide-react";
import {
  extractErrorMessage,
  listGameConfigs,
  listSnapshots,
  openPathInExplorer,
  readConfigFile,
  readConfigFromSnapshot,
  saveConfigFile,
  validateConfigContent,
} from "../api/tauri";
import type {
  ConfigFileContent,
  ConfigFileInfo,
  ConfigValidationResult,
  GameWithPaths,
  SnapshotConfigFile,
  SnapshotRecord,
} from "../types";
import { buildCollapsedDiffRows, computeLineDiff } from "../utils/diff";
import { formatBytes, formatDateTime, tagLabel } from "../utils/format";

interface ConfigEditorPanelProps {
  game: GameWithPaths;
  onConfigSaved: () => Promise<void>;
  onError: (message: string) => void;
}

type EditorViewMode = "edit" | "diff";

function formatBadgeClasses(format: string): string {
  switch (format) {
    case "json":
      return "border-sky-500/30 bg-sky-500/15 text-sky-300";
    case "ini":
      return "border-amber-500/30 bg-amber-500/15 text-amber-300";
    case "toml":
      return "border-violet-500/30 bg-violet-500/15 text-violet-300";
    case "xml":
      return "border-emerald-500/30 bg-emerald-500/15 text-emerald-300";
    case "cfg":
      return "border-teal-500/30 bg-teal-500/15 text-teal-300";
    default:
      return "border-zinc-700 bg-zinc-800 text-zinc-300";
  }
}

function snapshotOptionLabel(snap: SnapshotRecord): string {
  const pinMark = snap.pinned ? "[Закреплен] " : "";
  const noteSuffix = snap.note.trim()
    ? ` — ${snap.note.trim().slice(0, 42)}`
    : "";
  return `${pinMark}${tagLabel(snap.tag)} · ${formatDateTime(snap.createdAt)}${noteSuffix}`;
}

export function ConfigEditorPanel({
  game,
  onConfigSaved,
  onError,
}: ConfigEditorPanelProps) {
  const [files, setFiles] = useState<ConfigFileInfo[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotRecord[]>([]);
  const [isLoadingList, setIsLoadingList] = useState(true);
  const [searchQuery, setSearchQuery] = useState("");

  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const [loadedFile, setLoadedFile] = useState<ConfigFileContent | null>(null);
  const [draftContent, setDraftContent] = useState<string>("");
  const [isLoadingFile, setIsLoadingFile] = useState(false);

  const [viewMode, setViewMode] = useState<EditorViewMode>("edit");
  const [selectedSnapshotId, setSelectedSnapshotId] = useState<number | null>(null);
  const [snapshotConfig, setSnapshotConfig] = useState<SnapshotConfigFile | null>(null);
  const [isLoadingSnapshotConfig, setIsLoadingSnapshotConfig] = useState(false);
  const [onlyChangedLines, setOnlyChangedLines] = useState(false);

  const [validation, setValidation] = useState<ConfigValidationResult | null>(null);
  const [isValidating, setIsValidating] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [saveNotice, setSaveNotice] = useState<string | null>(null);

  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const gutterRef = useRef<HTMLDivElement | null>(null);

  const loadConfigListAndSnapshots = useCallback(
    async (gameId: number, keepSelection: boolean) => {
      setIsLoadingList(true);
      try {
        const [list, snaps] = await Promise.all([
          listGameConfigs(gameId),
          listSnapshots(gameId),
        ]);
        setFiles(list);
        setSnapshots(snaps);

        if (!keepSelection) {
          setSelectedPath(list.length > 0 ? list[0].path : null);
          setSelectedSnapshotId(snaps.length > 0 ? snaps[0].id : null);
        } else {
          setSelectedPath((current) => {
            if (current && list.some((f) => f.path === current)) {
              return current;
            }
            return list.length > 0 ? list[0].path : null;
          });
          setSelectedSnapshotId((current) => {
            if (current && snaps.some((s) => s.id === current)) {
              return current;
            }
            return snaps.length > 0 ? snaps[0].id : null;
          });
        }
      } catch (err) {
        onError(extractErrorMessage(err));
      } finally {
        setIsLoadingList(false);
      }
    },
    [onError]
  );

  useEffect(() => {
    setSelectedPath(null);
    setLoadedFile(null);
    setDraftContent("");
    setValidation(null);
    setSaveNotice(null);
    setSearchQuery("");
    setSnapshotConfig(null);
    setViewMode("edit");
    loadConfigListAndSnapshots(game.id, false);
  }, [game.id, loadConfigListAndSnapshots]);

  useEffect(() => {
    if (!selectedPath) {
      setLoadedFile(null);
      setDraftContent("");
      setValidation(null);
      setSnapshotConfig(null);
      return;
    }

    let active = true;
    const loadContent = async () => {
      setIsLoadingFile(true);
      setSaveNotice(null);
      try {
        const data = await readConfigFile(game.id, selectedPath);
        if (!active) {
          return;
        }
        setLoadedFile(data);
        setDraftContent(data.content);
        const result = await validateConfigContent(data.format, data.content);
        if (active) {
          setValidation(result);
        }
      } catch (err) {
        if (active) {
          onError(extractErrorMessage(err));
        }
      } finally {
        if (active) {
          setIsLoadingFile(false);
        }
      }
    };

    loadContent();
    return () => {
      active = false;
    };
  }, [game.id, selectedPath, onError]);

  useEffect(() => {
    if (!selectedPath || !selectedSnapshotId) {
      setSnapshotConfig(null);
      return;
    }

    let active = true;
    setIsLoadingSnapshotConfig(true);
    readConfigFromSnapshot(game.id, selectedSnapshotId, selectedPath)
      .then((res) => {
        if (active) {
          setSnapshotConfig(res);
        }
      })
      .catch((err) => {
        if (active) {
          setSnapshotConfig(null);
          onError(extractErrorMessage(err));
        }
      })
      .finally(() => {
        if (active) {
          setIsLoadingSnapshotConfig(false);
        }
      });

    return () => {
      active = false;
    };
  }, [game.id, selectedPath, selectedSnapshotId, onError]);

  useEffect(() => {
    if (!loadedFile) {
      return;
    }
    let active = true;
    setIsValidating(true);
    const timer = window.setTimeout(async () => {
      try {
        const result = await validateConfigContent(loadedFile.format, draftContent);
        if (active) {
          setValidation(result);
        }
      } catch {
        if (active) {
          setValidation(null);
        }
      } finally {
        if (active) {
          setIsValidating(false);
        }
      }
    }, 250);

    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [loadedFile, draftContent]);

  const isDirty = loadedFile !== null && draftContent !== loadedFile.content;
  const lineCount = useMemo(() => draftContent.split("\n").length, [draftContent]);

  const diffResult = useMemo(() => {
    if (!loadedFile || !snapshotConfig) {
      return null;
    }
    const baseText = snapshotConfig.found ? (snapshotConfig.content ?? "") : "";
    return computeLineDiff(baseText, draftContent);
  }, [loadedFile, snapshotConfig, draftContent]);

  const displayedDiffRows = useMemo(() => {
    if (!diffResult) {
      return [];
    }
    if (!onlyChangedLines) {
      return diffResult.lines;
    }
    return buildCollapsedDiffRows(diffResult.lines, 3);
  }, [diffResult, onlyChangedLines]);

  const filteredFiles = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) {
      return files;
    }
    return files.filter(
      (f) =>
        f.fileName.toLowerCase().includes(q) ||
        f.relativeDisplay.toLowerCase().includes(q) ||
        f.format.toLowerCase().includes(q)
    );
  }, [files, searchQuery]);

  const handleManualValidate = async () => {
    if (!loadedFile) {
      return;
    }
    setIsValidating(true);
    try {
      const result = await validateConfigContent(loadedFile.format, draftContent);
      setValidation(result);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsValidating(false);
    }
  };

  const handleFormatJson = () => {
    if (!loadedFile || loadedFile.format !== "json") {
      return;
    }
    try {
      const parsed = JSON.parse(draftContent);
      setDraftContent(`${JSON.stringify(parsed, null, 2)}\n`);
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const handleApplySnapshotVersion = () => {
    if (!snapshotConfig || !snapshotConfig.found || snapshotConfig.content === null) {
      return;
    }
    setDraftContent(snapshotConfig.content);
    setViewMode("edit");
    setSaveNotice(
      "Версия из снапшота загружена в редактор. Нажмите «Сохранить с бэкапом», чтобы записать ее на диск."
    );
  };

  const handleSave = useCallback(async () => {
    if (!loadedFile || !isDirty || isSaving) {
      return;
    }
    setSaveNotice(null);
    setIsSaving(true);
    try {
      const check = await validateConfigContent(loadedFile.format, draftContent);
      setValidation(check);
      if (!check.valid) {
        return;
      }

      const result = await saveConfigFile(game.id, loadedFile.path, draftContent);
      setLoadedFile((prev) =>
        prev
          ? {
              ...prev,
              content: draftContent,
              sizeBytes: result.sizeBytes,
              lastModified: result.lastModified,
            }
          : null
      );
      setSaveNotice(result.message);
      await Promise.all([loadConfigListAndSnapshots(game.id, true), onConfigSaved()]);
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsSaving(false);
    }
  }, [
    loadedFile,
    isDirty,
    isSaving,
    draftContent,
    game.id,
    loadConfigListAndSnapshots,
    onConfigSaved,
    onError,
  ]);

  const handleReset = () => {
    if (!loadedFile) {
      return;
    }
    setDraftContent(loadedFile.content);
    setSaveNotice(null);
  };

  const handleEditorKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      handleSave();
      return;
    }
    if (e.key === "Tab") {
      e.preventDefault();
      const target = e.currentTarget;
      const start = target.selectionStart;
      const end = target.selectionEnd;
      const nextValue = `${draftContent.slice(0, start)}  ${draftContent.slice(end)}`;
      setDraftContent(nextValue);
      window.requestAnimationFrame(() => {
        if (textareaRef.current) {
          textareaRef.current.selectionStart = start + 2;
          textareaRef.current.selectionEnd = start + 2;
        }
      });
    }
  };

  const handleEditorScroll = () => {
    if (textareaRef.current && gutterRef.current) {
      gutterRef.current.scrollTop = textareaRef.current.scrollTop;
    }
  };

  const handleOpenFileInExplorer = async (path: string) => {
    try {
      await openPathInExplorer(path);
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  if (isLoadingList) {
    return (
      <div className="flex h-64 items-center justify-center rounded-lg border border-zinc-800/80 bg-zinc-900/20 text-xs text-zinc-500">
        <Loader2 className="mr-2 h-4 w-4 animate-spin text-indigo-400" />
        Поиск файлов конфигурации...
      </div>
    );
  }

  if (files.length === 0) {
    return (
      <div className="rounded-xl border border-dashed border-zinc-800 bg-zinc-900/20 p-10 text-center">
        <FileCode className="mx-auto h-6 w-6 text-zinc-500" />
        <h3 className="mt-3 text-sm font-medium text-zinc-200">
          Текстовые конфиги не найдены
        </h3>
        <p className="mx-auto mt-1.5 max-w-md text-xs leading-relaxed text-zinc-500">
          В отслеживаемых путях игры не обнаружены текстовые файлы формата JSON, INI, TOML, XML
          или CFG (до 2 МБ). Вы можете добавить папку или отдельный файл конфига на вкладке
          «Пути сохранений».
        </p>
        <button
          type="button"
          onClick={() => loadConfigListAndSnapshots(game.id, false)}
          className="mt-4 inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-800"
        >
          <RefreshCw className="h-3.5 w-3.5" />
          Повторить поиск
        </button>
      </div>
    );
  }

  return (
    <div className="flex h-[calc(100vh-220px)] min-h-[460px] gap-4">
      <div className="flex w-64 shrink-0 flex-col rounded-lg border border-zinc-800/80 bg-zinc-900/30">
        <div className="flex items-center justify-between gap-2 border-b border-zinc-800/80 p-2.5">
          <div className="relative flex-1">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-zinc-500" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Поиск конфигов..."
              className="w-full rounded-md border border-zinc-800 bg-zinc-950 py-1 pr-2 pl-8 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
            />
          </div>
          <button
            type="button"
            onClick={() => loadConfigListAndSnapshots(game.id, true)}
            title="Обновить список файлов и снапшотов"
            className="rounded-md border border-zinc-800 bg-zinc-950 p-1.5 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-1.5">
          {filteredFiles.length === 0 ? (
            <div className="px-2 py-6 text-center text-xs text-zinc-500">
              Совпадений нет
            </div>
          ) : (
            <div className="space-y-1">
              {filteredFiles.map((file) => {
                const isSelected = selectedPath === file.path;
                const fileDirty = isSelected && isDirty;
                return (
                  <button
                    key={file.path}
                    type="button"
                    onClick={() => setSelectedPath(file.path)}
                    className={`w-full rounded-md px-2.5 py-2 text-left transition-colors ${
                      isSelected
                        ? "bg-zinc-800/90 text-zinc-100 ring-1 ring-zinc-700"
                        : "text-zinc-400 hover:bg-zinc-900/70 hover:text-zinc-200"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="truncate text-xs font-medium">
                        {file.fileName}
                      </span>
                      <div className="flex shrink-0 items-center gap-1.5">
                        {fileDirty && (
                          <span
                            title="Есть несохраненные правки"
                            className="h-1.5 w-1.5 rounded-full bg-amber-400"
                          />
                        )}
                        <span
                          className={`rounded border px-1 py-0.2 text-[9px] font-semibold uppercase ${formatBadgeClasses(
                            file.format
                          )}`}
                        >
                          {file.format}
                        </span>
                      </div>
                    </div>
                    <div
                      className="font-mono-path mt-1 truncate text-[10px] text-zinc-500"
                      title={file.relativeDisplay}
                    >
                      {file.relativeDisplay}
                    </div>
                    <div className="font-mono-path mt-0.5 text-[10px] text-zinc-600">
                      {formatBytes(file.sizeBytes)}
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </div>
      </div>

      <div className="flex min-w-0 flex-1 flex-col rounded-lg border border-zinc-800/80 bg-zinc-900/30">
        {isLoadingFile ? (
          <div className="flex flex-1 items-center justify-center text-xs text-zinc-500">
            <Loader2 className="mr-2 h-4 w-4 animate-spin text-indigo-400" />
            Чтение файла...
          </div>
        ) : loadedFile ? (
          <>
            <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/80 px-4 py-3">
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-xs font-semibold text-zinc-100">
                    {loadedFile.fileName}
                  </span>
                  <span
                    className={`rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${formatBadgeClasses(
                      loadedFile.format
                    )}`}
                  >
                    {loadedFile.format}
                  </span>
                  {isDirty && (
                    <span className="rounded border border-amber-500/30 bg-amber-500/10 px-1.5 py-0.5 text-[10px] font-medium text-amber-300">
                      Изменен
                    </span>
                  )}
                  {isValidating ? (
                    <span className="inline-flex items-center gap-1 text-[11px] text-zinc-500">
                      <Loader2 className="h-3 w-3 animate-spin" />
                      Проверка...
                    </span>
                  ) : validation ? (
                    validation.valid ? (
                      <span className="inline-flex items-center gap-1 text-[11px] text-emerald-400">
                        <CheckCircle2 className="h-3.5 w-3.5" />
                        Синтаксис валиден
                      </span>
                    ) : (
                      <span className="inline-flex items-center gap-1 text-[11px] text-red-400">
                        <AlertTriangle className="h-3.5 w-3.5" />
                        Ошибка синтаксиса
                        {validation.line ? ` (строка ${validation.line})` : ""}
                      </span>
                    )
                  ) : null}
                </div>
                <div
                  className="font-mono-path mt-1 truncate text-[11px] text-zinc-500"
                  title={loadedFile.path}
                >
                  {loadedFile.path}
                </div>
              </div>

              <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                <div className="flex items-center rounded-md border border-zinc-800 bg-zinc-950 p-0.5 text-xs">
                  <button
                    type="button"
                    onClick={() => setViewMode("edit")}
                    className={`inline-flex items-center gap-1.5 rounded px-2.5 py-1 text-xs font-medium transition-colors ${
                      viewMode === "edit"
                        ? "bg-zinc-800 text-zinc-100"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    <Code2 className="h-3.5 w-3.5" />
                    Редактор
                  </button>
                  <button
                    type="button"
                    onClick={() => setViewMode("diff")}
                    className={`inline-flex items-center gap-1.5 rounded px-2.5 py-1 text-xs font-medium transition-colors ${
                      viewMode === "diff"
                        ? "bg-zinc-800 text-zinc-100"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    <GitCompareArrows className="h-3.5 w-3.5" />
                    Сравнение
                    {diffResult && diffResult.hasChanges && (
                      <span className="font-mono-path ml-0.5 flex items-center gap-1 text-[10px]">
                        <span className="text-emerald-400">+{diffResult.addedCount}</span>
                        <span className="text-red-400">-{diffResult.removedCount}</span>
                      </span>
                    )}
                  </button>
                </div>

                <button
                  type="button"
                  onClick={() => handleOpenFileInExplorer(loadedFile.path)}
                  title="Показать файл в проводнике"
                  className="rounded-md border border-zinc-800 bg-zinc-950 p-1.5 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                </button>

                {viewMode === "edit" && (
                  <>
                    <button
                      type="button"
                      onClick={handleManualValidate}
                      className="rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-900"
                    >
                      Проверить
                    </button>

                    {loadedFile.format === "json" && (
                      <button
                        type="button"
                        onClick={handleFormatJson}
                        disabled={validation !== null && !validation.valid}
                        title="Отформатировать JSON"
                        className="inline-flex items-center gap-1 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-900 disabled:opacity-40"
                      >
                        <Wand2 className="h-3.5 w-3.5" />
                        Формат
                      </button>
                    )}

                    {isDirty && (
                      <button
                        type="button"
                        onClick={handleReset}
                        className="inline-flex items-center gap-1 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-900"
                      >
                        <RotateCcw className="h-3.5 w-3.5" />
                        Сбросить
                      </button>
                    )}
                  </>
                )}

                <button
                  type="button"
                  onClick={handleSave}
                  disabled={
                    !isDirty || isSaving || (validation !== null && !validation.valid)
                  }
                  className="inline-flex items-center gap-1.5 rounded-md bg-indigo-500 px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-indigo-400 disabled:cursor-not-allowed disabled:opacity-40"
                >
                  {isSaving ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Save className="h-3.5 w-3.5" />
                  )}
                  Сохранить с бэкапом
                </button>
              </div>
            </div>

            {viewMode === "diff" && (
              <div className="flex flex-wrap items-center justify-between gap-2.5 border-b border-zinc-800/80 bg-zinc-900/50 px-4 py-2.5 text-xs">
                {snapshots.length === 0 ? (
                  <span className="text-zinc-400">
                    Для сравнения создайте хотя бы один снапшот на вкладке «Снапшоты».
                  </span>
                ) : (
                  <>
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-zinc-400">Снапшот:</span>
                      <select
                        value={selectedSnapshotId ?? ""}
                        onChange={(e) =>
                          setSelectedSnapshotId(
                            e.target.value ? Number(e.target.value) : null
                          )
                        }
                        className="max-w-sm rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1 text-xs text-zinc-100 focus:border-indigo-500 focus:outline-none"
                      >
                        {snapshots.map((snap) => (
                          <option key={snap.id} value={snap.id}>
                            {snapshotOptionLabel(snap)}
                          </option>
                        ))}
                      </select>

                      {diffResult && (
                        <div className="flex items-center gap-2 pl-1">
                          {diffResult.hasChanges ? (
                            <>
                              <span className="font-mono-path rounded border border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0.5 text-[11px] text-emerald-300">
                                +{diffResult.addedCount}
                              </span>
                              <span className="font-mono-path rounded border border-red-500/30 bg-red-500/10 px-1.5 py-0.5 text-[11px] text-red-300">
                                -{diffResult.removedCount}
                              </span>
                            </>
                          ) : (
                            <span className="rounded border border-zinc-700 bg-zinc-800 px-2 py-0.5 text-[11px] text-zinc-300">
                              Без отличий
                            </span>
                          )}
                        </div>
                      )}
                    </div>

                    <div className="flex flex-wrap items-center gap-2">
                      <div className="flex items-center rounded-md border border-zinc-800 bg-zinc-950 p-0.5 text-[11px]">
                        <button
                          type="button"
                          onClick={() => setOnlyChangedLines(false)}
                          className={`rounded px-2 py-0.5 transition-colors ${
                            !onlyChangedLines
                              ? "bg-zinc-800 text-zinc-100"
                              : "text-zinc-400 hover:text-zinc-200"
                          }`}
                        >
                          Весь файл
                        </button>
                        <button
                          type="button"
                          onClick={() => setOnlyChangedLines(true)}
                          className={`rounded px-2 py-0.5 transition-colors ${
                            onlyChangedLines
                              ? "bg-zinc-800 text-zinc-100"
                              : "text-zinc-400 hover:text-zinc-200"
                          }`}
                        >
                          Только изменения
                        </button>
                      </div>

                      {snapshotConfig?.found && diffResult?.hasChanges && (
                        <button
                          type="button"
                          onClick={handleApplySnapshotVersion}
                          title="Подставить содержимое из снапшота в редактор"
                          className="inline-flex items-center gap-1.5 rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-xs text-zinc-200 hover:border-indigo-500/50 hover:bg-indigo-500/15 hover:text-indigo-200"
                        >
                          <ArrowDownToLine className="h-3.5 w-3.5" />
                          Подставить из снапшота
                        </button>
                      )}
                    </div>
                  </>
                )}
              </div>
            )}

            {validation && !validation.valid && validation.errorMessage && (
              <div className="flex items-start gap-2 border-b border-red-500/25 bg-red-500/10 px-4 py-2 text-xs text-red-200">
                <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-red-400" />
                <div>
                  <span className="font-medium">
                    {validation.line
                      ? `Строка ${validation.line}${
                          validation.column ? `, колонка ${validation.column}` : ""
                        }: `
                      : ""}
                  </span>
                  <span>{validation.errorMessage}</span>
                </div>
              </div>
            )}

            {saveNotice && (
              <div className="flex items-center justify-between gap-2 border-b border-emerald-500/25 bg-emerald-500/10 px-4 py-2 text-xs text-emerald-200">
                <span>{saveNotice}</span>
                <button
                  type="button"
                  onClick={() => setSaveNotice(null)}
                  className="rounded p-0.5 opacity-75 hover:opacity-100"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            )}

            {viewMode === "edit" ? (
              <div className="relative flex min-h-0 flex-1 overflow-hidden bg-zinc-950">
                <div
                  ref={gutterRef}
                  aria-hidden="true"
                  className="font-mono-path w-12 shrink-0 overflow-hidden border-r border-zinc-800/80 bg-zinc-950 py-3 pr-2.5 text-right text-xs leading-5 text-zinc-600 select-none"
                >
                  {Array.from({ length: lineCount }, (_, idx) => {
                    const num = idx + 1;
                    const isErrorLine =
                      validation !== null && !validation.valid && validation.line === num;
                    const isChangedVsSnap =
                      !isErrorLine &&
                      diffResult !== null &&
                      diffResult.changedNewLineNumbers.has(num);
                    return (
                      <div
                        key={num}
                        className={
                          isErrorLine
                            ? "rounded-xs bg-red-500/20 font-semibold text-red-400"
                            : isChangedVsSnap
                              ? "border-l-2 border-emerald-500/80 pl-1 text-emerald-400"
                              : ""
                        }
                      >
                        {num}
                      </div>
                    );
                  })}
                </div>

                <textarea
                  ref={textareaRef}
                  value={draftContent}
                  onChange={(e) => {
                    setDraftContent(e.target.value);
                    setSaveNotice(null);
                  }}
                  onKeyDown={handleEditorKeyDown}
                  onScroll={handleEditorScroll}
                  spellCheck={false}
                  wrap="off"
                  className="font-mono-path h-full flex-1 resize-none overflow-auto bg-zinc-950 p-3 text-xs leading-5 text-zinc-100 focus:outline-none"
                />
              </div>
            ) : (
              <div className="flex min-h-0 flex-1 flex-col overflow-hidden bg-zinc-950">
                {snapshots.length === 0 ? (
                  <div className="flex flex-1 flex-col items-center justify-center p-8 text-center">
                    <GitCompareArrows className="h-6 w-6 text-zinc-600" />
                    <p className="mt-2.5 text-xs text-zinc-400">
                      Нет снапшотов для сравнения
                    </p>
                  </div>
                ) : isLoadingSnapshotConfig ? (
                  <div className="flex flex-1 items-center justify-center text-xs text-zinc-500">
                    <Loader2 className="mr-2 h-4 w-4 animate-spin text-indigo-400" />
                    Чтение версии файла из снапшота...
                  </div>
                ) : (
                  <>
                    {snapshotConfig && !snapshotConfig.found && (
                      <div className="border-b border-amber-500/25 bg-amber-500/10 px-4 py-2 text-xs text-amber-200">
                        Этот файл отсутствовал в выбранном снапшоте — все текущие строки
                        отображены как добавленные.
                      </div>
                    )}

                    {diffResult && !diffResult.hasChanges ? (
                      <div className="flex flex-1 flex-col items-center justify-center p-8 text-center">
                        <CheckCircle2 className="h-6 w-6 text-emerald-400" />
                        <p className="mt-2.5 text-xs font-medium text-zinc-200">
                          Текущий файл полностью совпадает с версией в выбранном снапшоте
                        </p>
                        <p className="mt-1 text-[11px] text-zinc-500">
                          Выберите другой снапшот сверху или внесите правки в редакторе
                        </p>
                      </div>
                    ) : (
                      <div className="font-mono-path flex-1 overflow-auto text-xs leading-5">
                        <div className="sticky top-0 z-10 flex border-b border-zinc-800 bg-zinc-900/95 text-[10px] font-medium text-zinc-500 uppercase">
                          <div className="w-12 shrink-0 border-r border-zinc-800/80 px-2 py-1 text-right">
                            Снап.
                          </div>
                          <div className="w-12 shrink-0 border-r border-zinc-800/80 px-2 py-1 text-right">
                            Тек.
                          </div>
                          <div className="w-6 shrink-0 px-1 py-1 text-center" />
                          <div className="flex-1 px-2 py-1">
                            Снапшот (−) / Текущий файл (+)
                            {isDirty ? " · включая несохраненные правки" : ""}
                          </div>
                        </div>

                        <div className="min-w-max">
                          {displayedDiffRows.map((row, index) => {
                            if (row.kind === "separator") {
                              return (
                                <div
                                  key={`sep-${index}`}
                                  className="border-y border-zinc-800/80 bg-zinc-900/60 px-4 py-1 text-[11px] text-zinc-500"
                                >
                                  Скрыто неизмененных строк: {row.hiddenCount}
                                </div>
                              );
                            }

                            const rowBg =
                              row.kind === "added"
                                ? "bg-emerald-500/12 text-emerald-100"
                                : row.kind === "removed"
                                  ? "bg-red-500/12 text-red-100"
                                  : "text-zinc-400";

                            const gutterBg =
                              row.kind === "added"
                                ? "bg-emerald-500/15 text-emerald-400"
                                : row.kind === "removed"
                                  ? "bg-red-500/15 text-red-400"
                                  : "text-zinc-600";

                            const sign =
                              row.kind === "added"
                                ? "+"
                                : row.kind === "removed"
                                  ? "-"
                                  : " ";

                            const signColor =
                              row.kind === "added"
                                ? "text-emerald-400"
                                : row.kind === "removed"
                                  ? "text-red-400"
                                  : "text-zinc-700";

                            return (
                              <div key={`line-${index}`} className={`flex ${rowBg}`}>
                                <div
                                  className={`w-12 shrink-0 border-r border-zinc-800/60 px-2 text-right select-none ${gutterBg}`}
                                >
                                  {row.oldLineNumber ?? ""}
                                </div>
                                <div
                                  className={`w-12 shrink-0 border-r border-zinc-800/60 px-2 text-right select-none ${gutterBg}`}
                                >
                                  {row.newLineNumber ?? ""}
                                </div>
                                <div
                                  className={`w-6 shrink-0 text-center font-semibold select-none ${signColor}`}
                                >
                                  {sign}
                                </div>
                                <div className="flex-1 pr-4 whitespace-pre">
                                  {row.text.length > 0 ? row.text : " "}
                                </div>
                              </div>
                            );
                          })}
                        </div>
                      </div>
                    )}
                  </>
                )}
              </div>
            )}

            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-zinc-800/80 bg-zinc-900/40 px-4 py-2 text-[11px] text-zinc-500">
              <div className="flex items-center gap-3">
                <span>Строк: {lineCount}</span>
                <span className="font-mono-path">
                  {formatBytes(new TextEncoder().encode(draftContent).length)}
                </span>
                {loadedFile.lastModified && (
                  <span>Изменен: {formatDateTime(loadedFile.lastModified)}</span>
                )}
              </div>
              <div className="flex items-center gap-1.5 text-zinc-400">
                <ShieldCheck className="h-3.5 w-3.5 text-emerald-400" />
                <span>Перед записью автоматически создается бэкап (Ctrl+S)</span>
              </div>
            </div>
          </>
        ) : (
          <div className="flex flex-1 items-center justify-center text-xs text-zinc-500">
            Выберите файл конфигурации слева
          </div>
        )}
      </div>
    </div>
  );
}
