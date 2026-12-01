export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 Б";
  }
  const units = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
  const exponent = Math.min(
    Math.floor(Math.log(bytes) / Math.log(1024)),
    units.length - 1
  );
  const value = bytes / Math.pow(1024, exponent);
  const formatted = exponent === 0 ? value.toFixed(0) : value < 10 ? value.toFixed(2) : value.toFixed(1);
  return `${formatted} ${units[exponent]}`;
}

export function formatDateTime(unixSeconds: number | null | undefined): string {
  if (!unixSeconds || unixSeconds <= 0) {
    return "Нет данных";
  }
  const date = new Date(unixSeconds * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(date.getDate())}.${pad(date.getMonth() + 1)}.${date.getFullYear()} ${pad(
    date.getHours()
  )}:${pad(date.getMinutes())}`;
}

export function formatRelativeTime(unixSeconds: number | null | undefined): string {
  if (!unixSeconds || unixSeconds <= 0) {
    return "Неизвестно";
  }
  const nowSeconds = Math.floor(Date.now() / 1000);
  const diff = Math.max(0, nowSeconds - unixSeconds);

  if (diff < 60) {
    return "только что";
  }
  if (diff < 3600) {
    return `${Math.floor(diff / 60)} мин. назад`;
  }
  if (diff < 86400) {
    return `${Math.floor(diff / 3600)} ч. назад`;
  }
  const days = Math.floor(diff / 86400);
  if (days < 30) {
    return `${days} дн. назад`;
  }
  if (days < 365) {
    return `${Math.floor(days / 30)} мес. назад`;
  }
  return `${Math.floor(days / 365)} г. назад`;
}

export function sourceLabel(source: string): string {
  switch (source) {
    case "manifest":
      return "Ludusavi";
    case "steam":
      return "Steam";
    case "emulator":
      return "Эмулятор";
    case "heuristic":
      return "Эвристика";
    case "manual":
      return "Вручную";
    default:
      return source;
  }
}

export function categoryLabel(category: string): string {
  switch (category) {
    case "config":
      return "Конфиги";
    case "mixed":
      return "Сохранения и конфиги";
    default:
      return "Сохранения";
  }
}

export function formatDuration(ms: number): string {
  if (ms < 1000) {
    return `${ms} мс`;
  }
  return `${(ms / 1000).toFixed(2)} с`;
}

export function tagLabel(tag: string): string {
  switch (tag) {
    case "manual":
      return "Ручной";
    case "auto":
      return "Авто";
    case "pre-restore":
      return "Перед откатом";
    case "pre-config":
      return "Перед конфигом";
    case "milestone":
      return "Чекпоинт";
    case "before-mod":
      return "Перед модом";
    case "clean":
      return "Чистый";
    default:
      return tag;
  }
}
