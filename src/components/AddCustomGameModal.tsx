import { useEffect, useState } from "react";
import {
  FilePlus,
  FolderPlus,
  Loader2,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import {
  extractErrorMessage,
  pickFileDialog,
  pickFolderDialog,
} from "../api/tauri";
import type { AddCustomGameRequest, CustomPathInput } from "../types";

interface AddCustomGameModalProps {
  isOpen: boolean;
  onClose: () => void;
  onSubmit: (request: AddCustomGameRequest, createInitialSnapshot: boolean) => Promise<void>;
  onError: (message: string) => void;
}

export function AddCustomGameModal({
  isOpen,
  onClose,
  onSubmit,
  onError,
}: AddCustomGameModalProps) {
  const [name, setName] = useState("");
  const [paths, setPaths] = useState<CustomPathInput[]>([]);
  const [draftPath, setDraftPath] = useState("");
  const [draftCategory, setDraftCategory] = useState("save");
  const [autoBackup, setAutoBackup] = useState(true);
  const [createInitialSnapshot, setCreateInitialSnapshot] = useState(false);
  const [isSubmitting, setIsSubmitting] = useState(false);

  useEffect(() => {
    if (!isOpen) {
      return;
    }
    setName("");
    setPaths([]);
    setDraftPath("");
    setDraftCategory("save");
    setAutoBackup(true);
    setCreateInitialSnapshot(false);

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isOpen, onClose]);

  if (!isOpen) {
    return null;
  }

  const inferNameFromPath = (pickedPath: string) => {
    if (name.trim().length > 0) {
      return;
    }
    const clean = pickedPath.replace(/[\\/]+$/, "");
    const parts = clean.split(/[\\/]/);
    const tail = parts[parts.length - 1];
    if (tail) {
      setName(tail);
    }
  };

  const appendPath = (rawPath: string, category: string) => {
    const trimmed = rawPath.trim();
    if (!trimmed) {
      return;
    }
    setPaths((prev) => {
      if (prev.some((item) => item.path.toLowerCase() === trimmed.toLowerCase())) {
        return prev;
      }
      return [...prev, { path: trimmed, category }];
    });
    inferNameFromPath(trimmed);
  };

  const handlePickFolder = async () => {
    try {
      const picked = await pickFolderDialog();
      if (picked) {
        appendPath(picked, draftCategory);
      }
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const handlePickFile = async () => {
    try {
      const picked = await pickFileDialog();
      if (picked) {
        appendPath(picked, draftCategory === "save" ? "config" : draftCategory);
      }
    } catch (err) {
      onError(extractErrorMessage(err));
    }
  };

  const handleAddDraftPath = () => {
    if (!draftPath.trim()) {
      return;
    }
    appendPath(draftPath, draftCategory);
    setDraftPath("");
  };

  const handleRemovePath = (index: number) => {
    setPaths((prev) => prev.filter((_, idx) => idx !== index));
  };

  const handleChangePathCategory = (index: number, category: string) => {
    setPaths((prev) =>
      prev.map((item, idx) => (idx === index ? { ...item, category } : item))
    );
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const finalPaths = [...paths];
    if (draftPath.trim()) {
      const trimmed = draftPath.trim();
      if (!finalPaths.some((p) => p.path.toLowerCase() === trimmed.toLowerCase())) {
        finalPaths.push({ path: trimmed, category: draftCategory });
      }
    }
    if (!name.trim()) {
      onError("Введите название игры");
      return;
    }
    if (finalPaths.length === 0) {
      onError("Добавьте хотя бы одну папку или файл");
      return;
    }

    setIsSubmitting(true);
    try {
      await onSubmit(
        {
          name: name.trim(),
          paths: finalPaths,
          autoBackup,
        },
        createInitialSnapshot
      );
      onClose();
    } catch (err) {
      onError(extractErrorMessage(err));
    } finally {
      setIsSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs">
      <div className="w-full max-w-xl rounded-xl border border-zinc-800 bg-zinc-950 shadow-2xl">
        <div className="flex items-center justify-between border-b border-zinc-800/80 px-5 py-4">
          <div>
            <h3 className="text-sm font-semibold text-zinc-100">
              Добавить кастомную игру
            </h3>
            <p className="mt-0.5 text-xs text-zinc-500">
              Укажите название и один или несколько путей к сохранениям и конфигам
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-md p-1 text-zinc-500 hover:bg-zinc-900 hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-4 p-5">
          <div>
            <label className="block text-xs font-medium text-zinc-300">
              Название игры
            </label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Например: Age of Wonders 4"
              autoFocus
              className="mt-1.5 w-full rounded-md border border-zinc-800 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-zinc-300">
              Пути сохранений и конфигов
            </label>
            <div className="mt-1.5 flex flex-wrap items-center gap-2">
              <input
                type="text"
                value={draftPath}
                onChange={(e) => setDraftPath(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    handleAddDraftPath();
                  }
                }}
                placeholder="C:\Users\...\Saved Games\Game"
                className="font-mono-path min-w-[200px] flex-1 rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 focus:border-indigo-500 focus:outline-none"
              />
              <select
                value={draftCategory}
                onChange={(e) => setDraftCategory(e.target.value)}
                className="rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-200 focus:border-indigo-500 focus:outline-none"
              >
                <option value="save">Сохранения</option>
                <option value="config">Конфиги</option>
                <option value="mixed">Смешанный</option>
              </select>
              <button
                type="button"
                onClick={handleAddDraftPath}
                title="Добавить введенный путь"
                className="rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-200 hover:border-zinc-700 hover:bg-zinc-800"
              >
                <Plus className="h-3.5 w-3.5" />
              </button>
            </div>

            <div className="mt-2 flex items-center gap-2">
              <button
                type="button"
                onClick={handlePickFolder}
                className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-800"
              >
                <FolderPlus className="h-3.5 w-3.5" />
                Выбрать папку...
              </button>
              <button
                type="button"
                onClick={handlePickFile}
                className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs text-zinc-300 hover:border-zinc-700 hover:bg-zinc-800"
              >
                <FilePlus className="h-3.5 w-3.5" />
                Выбрать файл...
              </button>
            </div>

            {paths.length > 0 && (
              <div className="mt-3 max-h-40 space-y-1.5 overflow-y-auto rounded-lg border border-zinc-800/80 bg-zinc-900/40 p-2">
                {paths.map((item, idx) => (
                  <div
                    key={item.path}
                    className="flex items-center justify-between gap-2 rounded bg-zinc-950 px-2.5 py-1.5 text-xs"
                  >
                    <span
                      className="font-mono-path min-w-0 flex-1 truncate text-[11px] text-zinc-300"
                      title={item.path}
                    >
                      {item.path}
                    </span>
                    <select
                      value={item.category}
                      onChange={(e) => handleChangePathCategory(idx, e.target.value)}
                      className="rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 text-[11px] text-zinc-300 focus:outline-none"
                    >
                      <option value="save">Сохранения</option>
                      <option value="config">Конфиги</option>
                      <option value="mixed">Смешанный</option>
                    </select>
                    <button
                      type="button"
                      onClick={() => handleRemovePath(idx)}
                      className="rounded p-1 text-zinc-500 hover:bg-zinc-800 hover:text-red-400"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>

          <div className="space-y-2 rounded-lg border border-zinc-800/80 bg-zinc-900/30 p-3">
            <label className="flex cursor-pointer items-center justify-between text-xs text-zinc-300 select-none">
              <span>Включить фоновый автобэкап (debounce 5 с)</span>
              <input
                type="checkbox"
                checked={autoBackup}
                onChange={(e) => setAutoBackup(e.target.checked)}
                className="h-3.5 w-3.5 rounded border-zinc-700 bg-zinc-900 accent-indigo-500"
              />
            </label>
            <label className="flex cursor-pointer items-center justify-between text-xs text-zinc-300 select-none">
              <span>Сразу создать первый снапшот после добавления</span>
              <input
                type="checkbox"
                checked={createInitialSnapshot}
                onChange={(e) => setCreateInitialSnapshot(e.target.checked)}
                className="h-3.5 w-3.5 rounded border-zinc-700 bg-zinc-900 accent-indigo-500"
              />
            </label>
          </div>

          <div className="flex items-center justify-end gap-2 border-t border-zinc-800/80 pt-4">
            <button
              type="button"
              onClick={onClose}
              className="rounded-md border border-zinc-800 bg-zinc-900 px-3.5 py-1.5 text-xs text-zinc-300 hover:bg-zinc-800"
            >
              Отмена
            </button>
            <button
              type="submit"
              disabled={isSubmitting}
              className="inline-flex items-center gap-2 rounded-md bg-indigo-500 px-4 py-1.5 text-xs font-medium text-white hover:bg-indigo-400 disabled:opacity-50"
            >
              {isSubmitting && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
              Добавить игру
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
