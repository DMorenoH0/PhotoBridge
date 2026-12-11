/**
 * Pure selection helpers for the comparison gallery.
 *
 * Selections are keyed by device id and then by media id. Keeping them in a
 * plain object makes whole-library bulk selections possible without mounting
 * every tile, so virtualization does not limit what can be selected.
 */
export interface Selectable {
  id: string;
}

export type SelectionMap<T extends Selectable> = Record<string, T>;

/** Toggle one item, returning a new map (never mutates the input). */
export function toggleInSelection<T extends Selectable>(
  selection: SelectionMap<T>,
  item: T,
): SelectionMap<T> {
  const next = { ...selection };
  if (next[item.id]) delete next[item.id];
  else next[item.id] = item;
  return next;
}

/** Build a selection containing every item exactly once. */
export function selectionFromItems<T extends Selectable>(
  items: readonly T[],
): SelectionMap<T> {
  const selection: SelectionMap<T> = {};
  for (const item of items) selection[item.id] = item;
  return selection;
}

/**
 * Replace the selection of one or more devices while leaving the other
 * device's selection untouched. Used by "select all photos/videos" and by
 * "select both".
 */
export function mergeDeviceSelections<T extends Selectable>(
  selections: Record<string, SelectionMap<T>>,
  updates: ReadonlyArray<{ deviceId: string; items: readonly T[] }>,
): Record<string, SelectionMap<T>> {
  const next = { ...selections };
  for (const { deviceId, items } of updates) {
    next[deviceId] = selectionFromItems(items);
  }
  return next;
}

/** Selected items in insertion order, ready for a transfer request. */
export function selectedValues<T extends Selectable>(
  selection: SelectionMap<T> | undefined,
): T[] {
  return Object.values(selection ?? {});
}
