/**
 * Load something for a page and expose its three states. `slow` turns true only after 300 ms, so a
 * fast answer never flashes a skeleton (ui-craft S3.21). Reactive values read inside `load` re-run it.
 */
export function query<T>(load: () => Promise<T>) {
  let data = $state.raw<T | undefined>(undefined);
  let error = $state('');
  let slow = $state(false);
  let latest = 0;

  function run() {
    const mine = ++latest;
    const timer = setTimeout(() => { if (mine === latest) slow = true; }, 300);
    load()
      .then((value) => { if (mine === latest) { data = value; error = ''; } })
      .catch((reason) => { if (mine === latest) error = reason instanceof Error ? reason.message : String(reason); })
      .finally(() => { clearTimeout(timer); if (mine === latest) slow = false; });
  }
  $effect(run);

  return {
    get data() { return data; },
    get error() { return error; },
    get slow() { return slow; },
    retry: run,
  };
}
