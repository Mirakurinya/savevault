export type DiffLineKind = "equal" | "added" | "removed";

export interface DiffLine {
  kind: DiffLineKind;
  oldLineNumber: number | null;
  newLineNumber: number | null;
  text: string;
}

export interface DiffSeparator {
  kind: "separator";
  hiddenCount: number;
}

export type DiffDisplayRow = DiffLine | DiffSeparator;

export interface DiffResult {
  lines: DiffLine[];
  addedCount: number;
  removedCount: number;
  hasChanges: boolean;
  changedNewLineNumbers: Set<number>;
}

function splitNormalizedLines(text: string): string[] {
  if (text.length === 0) {
    return [];
  }
  return text.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n");
}

function computeMyersOps(
  a: string[],
  b: string[]
): Array<{ kind: DiffLineKind; text: string }> {
  const n = a.length;
  const m = b.length;
  const max = n + m;
  const offset = max;
  const v = new Int32Array(2 * max + 1);
  const trace: Int32Array[] = [];

  for (let d = 0; d <= max; d++) {
    trace.push(v.slice());
    for (let k = -d; k <= d; k += 2) {
      let x: number;
      if (k === -d || (k !== d && v[offset + k - 1] < v[offset + k + 1])) {
        x = v[offset + k + 1];
      } else {
        x = v[offset + k - 1] + 1;
      }
      let y = x - k;
      while (x < n && y < m && a[x] === b[y]) {
        x++;
        y++;
      }
      v[offset + k] = x;
      if (x >= n && y >= m) {
        return backtrackMyers(a, b, trace, offset, d);
      }
    }
  }

  return [
    ...a.map((text) => ({ kind: "removed" as const, text })),
    ...b.map((text) => ({ kind: "added" as const, text })),
  ];
}

function backtrackMyers(
  a: string[],
  b: string[],
  trace: Int32Array[],
  offset: number,
  maxD: number
): Array<{ kind: DiffLineKind; text: string }> {
  const ops: Array<{ kind: DiffLineKind; text: string }> = [];
  let x = a.length;
  let y = b.length;

  for (let d = maxD; d > 0; d--) {
    const prevV = trace[d];
    const k = x - y;
    let prevK: number;
    if (k === -d || (k !== d && prevV[offset + k - 1] < prevV[offset + k + 1])) {
      prevK = k + 1;
    } else {
      prevK = k - 1;
    }
    const prevX = prevV[offset + prevK];
    const prevY = prevX - prevK;

    while (x > prevX && y > prevY) {
      ops.push({ kind: "equal", text: a[x - 1] });
      x--;
      y--;
    }

    if (x === prevX) {
      ops.push({ kind: "added", text: b[y - 1] });
      y--;
    } else {
      ops.push({ kind: "removed", text: a[x - 1] });
      x--;
    }
  }

  while (x > 0 && y > 0) {
    ops.push({ kind: "equal", text: a[x - 1] });
    x--;
    y--;
  }

  ops.reverse();
  return ops;
}

export function computeLineDiff(oldText: string, newText: string): DiffResult {
  const oldLines = splitNormalizedLines(oldText);
  const newLines = splitNormalizedLines(newText);

  let prefixLen = 0;
  const minLen = Math.min(oldLines.length, newLines.length);
  while (prefixLen < minLen && oldLines[prefixLen] === newLines[prefixLen]) {
    prefixLen++;
  }

  let suffixLen = 0;
  while (
    suffixLen < minLen - prefixLen &&
    oldLines[oldLines.length - 1 - suffixLen] ===
      newLines[newLines.length - 1 - suffixLen]
  ) {
    suffixLen++;
  }

  const lines: DiffLine[] = [];
  const changedNewLineNumbers = new Set<number>();
  let oldNum = 1;
  let newNum = 1;
  let addedCount = 0;
  let removedCount = 0;

  for (let i = 0; i < prefixLen; i++) {
    lines.push({
      kind: "equal",
      oldLineNumber: oldNum++,
      newLineNumber: newNum++,
      text: oldLines[i],
    });
  }

  const midOld = oldLines.slice(prefixLen, oldLines.length - suffixLen);
  const midNew = newLines.slice(prefixLen, newLines.length - suffixLen);

  const midOps =
    midOld.length === 0 && midNew.length === 0
      ? []
      : midOld.length + midNew.length > 8000
        ? [
            ...midOld.map((text) => ({ kind: "removed" as const, text })),
            ...midNew.map((text) => ({ kind: "added" as const, text })),
          ]
        : computeMyersOps(midOld, midNew);

  for (const op of midOps) {
    if (op.kind === "equal") {
      lines.push({
        kind: "equal",
        oldLineNumber: oldNum++,
        newLineNumber: newNum++,
        text: op.text,
      });
    } else if (op.kind === "removed") {
      removedCount++;
      lines.push({
        kind: "removed",
        oldLineNumber: oldNum++,
        newLineNumber: null,
        text: op.text,
      });
    } else {
      addedCount++;
      changedNewLineNumbers.add(newNum);
      lines.push({
        kind: "added",
        oldLineNumber: null,
        newLineNumber: newNum++,
        text: op.text,
      });
    }
  }

  for (let i = oldLines.length - suffixLen; i < oldLines.length; i++) {
    lines.push({
      kind: "equal",
      oldLineNumber: oldNum++,
      newLineNumber: newNum++,
      text: oldLines[i],
    });
  }

  return {
    lines,
    addedCount,
    removedCount,
    hasChanges: addedCount > 0 || removedCount > 0,
    changedNewLineNumbers,
  };
}

export function buildCollapsedDiffRows(
  lines: DiffLine[],
  contextLines: number
): DiffDisplayRow[] {
  const visible = new Uint8Array(lines.length);
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].kind !== "equal") {
      const start = Math.max(0, i - contextLines);
      const end = Math.min(lines.length - 1, i + contextLines);
      for (let j = start; j <= end; j++) {
        visible[j] = 1;
      }
    }
  }

  const rows: DiffDisplayRow[] = [];
  let hiddenRun = 0;

  for (let i = 0; i < lines.length; i++) {
    if (visible[i] === 1) {
      if (hiddenRun > 0) {
        rows.push({ kind: "separator", hiddenCount: hiddenRun });
        hiddenRun = 0;
      }
      rows.push(lines[i]);
    } else {
      hiddenRun++;
    }
  }

  if (hiddenRun > 0) {
    rows.push({ kind: "separator", hiddenCount: hiddenRun });
  }

  return rows;
}
