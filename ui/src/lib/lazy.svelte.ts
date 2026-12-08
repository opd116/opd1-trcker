// A component whose code loads the first time it is shown (lightness, R219: the pages other than Live and the profile
// drawer). The component is kept in state and rendered like any other, inside the caller's own `<svelte:boundary>`: a
// component built in an `{#await}` branch is built from the promise's callback, and a crash on its first render there
// skips the boundary (an unhandled rejection, the page left blank and busy).

export interface Lazy<T> {
  /** The component once its code has loaded (at once on every later call), else null; the first call starts the load. */
  get(): T | null;
  /** The last load failed (reported through `onError`); the next `get()` that finds no load running tries again. */
  readonly failed: boolean;
}

export function lazy<T>(load: () => Promise<{ default: T }>, onError: (err: unknown) => void): Lazy<T> {
  let component = $state.raw<T | null>(null);
  let failed = $state(false);
  /** A load is running: `get()` is called on every render, and one request is enough. Not state: `get()` runs inside
   *  the template's reactions, which must not write state. */
  let loading = false;
  return {
    get() {
      if (component === null && !loading) {
        loading = true;
        load().then(
          (m) => {
            loading = false;
            failed = false;
            component = m.default;
          },
          (err: unknown) => {
            loading = false;
            failed = true;
            onError(err);
          },
        );
      }
      return component;
    },
    get failed() {
      return failed;
    },
  };
}
