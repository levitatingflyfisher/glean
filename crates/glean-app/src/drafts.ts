/**
 * In-memory drafts for modal forms.
 *
 * A modal is where typed work lives, and closing one — on purpose, or with a
 * stray Escape or click — used to throw that work away (WP-06 / a·F2). Every
 * modal form now mirrors its state here on each change and seeds itself back
 * from here on mount, so reopening picks up exactly where the user left off.
 * A draft is cleared only by a SUCCESSFUL submit: an error keeps it, because
 * that is precisely when the user still needs it.
 *
 * Deliberately a plain module-level `Map`:
 * - it is process-local and never persisted, so a draft can't outlive the app
 *   or leak transaction text into storage the user didn't ask us to write to;
 * - it is untyped at rest and cast on read — every value in it was put there
 *   by the same component that reads it back, keyed by that component.
 */
const drafts = new Map<string, unknown>();

/** The draft stored under `key`, or `undefined` when there is none. */
export function getDraft<T>(key: string): T | undefined {
  return drafts.get(key) as T | undefined;
}

/** Record (or replace) the draft under `key`. */
export function setDraft<T>(key: string, value: T): void {
  drafts.set(key, value);
}

/** Forget the draft under `key` — call this only after a successful submit. */
export function clearDraft(key: string): void {
  drafts.delete(key);
}

/** Test-only: drop every draft so one test can't leak into the next. */
export function resetDrafts(): void {
  drafts.clear();
}

/**
 * Record only what the user actually typed.
 *
 * A form's computed defaults are not work — they are a starting point that the
 * app recomputes from live context (the period being viewed, today's date, the
 * first available envelope). Drafting them freezes that context: an untouched
 * March date, saved once, would follow the user into April and file the
 * transaction in the wrong journal. So each field is compared against its
 * current default and stored only when it differs, and a form nobody has typed
 * into stores nothing at all.
 *
 * Callers seed with `draft?.field ?? currentDefault`, which therefore always
 * recomputes an untouched field and always restores a typed one.
 */
export function setTypedDraft<T extends Record<string, string>>(
  key: string, values: T, defaults: T,
): void {
  const typed: Partial<T> = {};
  let anyTyped = false;
  for (const field of Object.keys(values) as (keyof T)[]) {
    if (values[field] !== defaults[field]) {
      typed[field] = values[field];
      anyTyped = true;
    }
  }
  if (anyTyped) setDraft<Partial<T>>(key, typed);
  else          clearDraft(key);
}
