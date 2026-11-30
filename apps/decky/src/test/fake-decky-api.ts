// A minimal fake of `@decky/api` for tests.

export const toasts: Array<{ title: unknown; body: unknown }> = [];

export const toaster = {
  toast(toast: { title: unknown; body: unknown }) {
    toasts.push(toast);
    return { data: toast, dismiss: () => undefined };
  },
};

/** What the file picker answers next (`null`: the user closed it). */
export const picker: { answer: { path: string; realpath: string } | null; calls: unknown[][] } = { answer: null, calls: [] };

export async function openFilePicker(...args: unknown[]) {
  picker.calls.push(args);
  if (!picker.answer) throw new Error("closed");
  return picker.answer;
}

export const call = async (): Promise<never> => {
  throw new Error("the fake Decky bridge has no plugin backend");
};

export const callable = () => call;
export const addEventListener = () => () => undefined;
export const removeEventListener = () => undefined;
export const definePlugin = <T>(fn: T): T => fn;
export const routerHook = {};
export const useQuickAccessVisible = () => true;

export function resetDeckyApi(): void {
  toasts.length = 0;
  picker.answer = null;
  picker.calls.length = 0;
}
