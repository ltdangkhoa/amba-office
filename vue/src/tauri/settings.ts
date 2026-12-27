/** The choices the editors remember on this computer. Without a storage a choice holds until the file closes. */
export const localSetting = {
  load(key: string): string | null {
    try {
      return localStorage.getItem(key);
    } catch {
      return null;
    }
  },
  save(key: string, value: string): void {
    try {
      localStorage.setItem(key, value);
    } catch {
      // No storage.
    }
  },
};
