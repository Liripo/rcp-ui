import { signal, Storage } from "nsh";

export type CloseBehavior = "tray" | "quit";

const storageKey = "closeBehavior";

export function createCloseBehavior() {
  const mode = signal<CloseBehavior>("tray");
  const ready = signal(false);
  const loaded = Storage.getItem(storageKey)
    .then((saved) => { if (saved === "quit") mode.set(saved); })
    .catch(() => {})
    .finally(() => ready.set(true));

  async function select(value: CloseBehavior) {
    await Storage.setItem(storageKey, value);
    mode.set(value);
  }

  return { mode, ready, loaded, select };
}
