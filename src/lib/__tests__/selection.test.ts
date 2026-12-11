import { describe, expect, it } from "vitest";
import {
  mergeDeviceSelections,
  selectedValues,
  selectionFromItems,
  toggleInSelection,
  type SelectionMap,
} from "../selection";

interface Item {
  id: string;
  name: string;
}

const photo = (id: string): Item => ({ id, name: `${id}.jpg` });

describe("selection helpers", () => {
  it("toggles a single item on and off without mutating the input", () => {
    const empty: SelectionMap<Item> = {};
    const once = toggleInSelection(empty, photo("a"));
    expect(Object.keys(once)).toEqual(["a"]);
    expect(empty).toEqual({});

    const twice = toggleInSelection(once, photo("a"));
    expect(twice).toEqual({});
    expect(once).toEqual({ a: photo("a") });
  });

  it("builds a whole-library selection even for very large lists", () => {
    const items = Array.from({ length: 10_000 }, (_, index) =>
      photo(`m${index}`),
    );
    const selection = selectionFromItems(items);
    expect(Object.keys(selection)).toHaveLength(10_000);
    expect(selectedValues(selection)).toHaveLength(10_000);
  });

  it("replaces one device without touching the other", () => {
    const left = [photo("l1"), photo("l2")];
    const right = [photo("r1")];
    const initial = {
      left: selectionFromItems(left),
      right: selectionFromItems(right),
    };

    const onlyPhotos = [photo("l1")];
    const next = mergeDeviceSelections(initial, [
      { deviceId: "left", items: onlyPhotos },
      { deviceId: "right", items: [] },
    ]);

    expect(Object.keys(next.left)).toEqual(["l1"]);
    expect(next.right).toEqual({});
    // The original map is untouched so React state updates stay predictable.
    expect(Object.keys(initial.left)).toEqual(["l1", "l2"]);
    expect(Object.keys(initial.right)).toEqual(["r1"]);
  });

  it("selects both devices in one update", () => {
    const next = mergeDeviceSelections({}, [
      { deviceId: "left", items: [photo("l1"), photo("l2")] },
      { deviceId: "right", items: [photo("r1"), photo("r2"), photo("r3")] },
    ]);
    expect(Object.keys(next.left)).toHaveLength(2);
    expect(Object.keys(next.right)).toHaveLength(3);
  });

  it("deduplicates items that share an id (last one wins)", () => {
    const selection = selectionFromItems([
      { id: "same", name: "old.jpg" },
      { id: "same", name: "new.jpg" },
    ]);
    expect(Object.keys(selection)).toEqual(["same"]);
    expect(selection.same.name).toBe("new.jpg");
  });
});
