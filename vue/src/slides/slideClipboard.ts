/** Longest wait for the clipboard, ms: one that takes longer counts as refused. */
const COPY_MS = 3000;

/** Whether the clipboard took `text`. */
export function copyToClipboard(text: string): Promise<boolean> {
  return new Promise((done) => {
    const timer = setTimeout(() => done(false), COPY_MS);
    const end = (ok: boolean) => (clearTimeout(timer), done(ok));
    // A page without a clipboard throws at once.
    Promise.resolve()
      .then(() => navigator.clipboard.writeText(text))
      .then(() => end(true), () => end(false));
  });
}
