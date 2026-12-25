// The prompt of a protected file: a wrong password says so and lets the person try again, Cancel leaves
// a short note, and the password goes to the host's `unlock` and nowhere else, however the prompt ends.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, ref } from "vue";
import { PasswordPrompt, provideOfficeI18n } from "..";
import source from "./PasswordPrompt.vue?raw";

const SECRET = "s3cret-Ünique";
const unlock = vi.fn<(password: string) => Promise<unknown>>();
let w: VueWrapper;
const mountPrompt = (props: object = {}) => (w = mount(PasswordPrompt, { props: { unlock, ...props }, attachTo: document.body }));
const $ = (id: string) => w.find(`[data-testid='office-password-${id}']`);
const input = () => $("input").element as HTMLInputElement;
async function submit(password = SECRET) {
  await $("input").setValue(password);
  await $("prompt").trigger("submit");
  await flushPromises();
}

beforeEach(() => void unlock.mockReset().mockResolvedValue(undefined));
afterEach(() => {
  w.unmount();
  vi.restoreAllMocks();
  document.body.innerHTML = "";
});

describe("the password prompt", () => {
  it("opens the file with what was typed, once", async () => {
    let done!: () => void;
    unlock.mockReturnValue(new Promise<void>((r) => (done = r)));
    mountPrompt();
    expect(input().type).toBe("password");
    expect(input().autocomplete).toBe("off");
    await $("prompt").trigger("submit");
    expect(unlock).not.toHaveBeenCalled();
    await submit();
    await $("prompt").trigger("submit");
    expect(unlock.mock.calls).toEqual([[SECRET]]);
    expect([input().value, input().disabled, w.emitted("unlocked")]).toEqual(["", true, undefined]);
    done();
    await flushPromises();
    expect(w.emitted("unlocked")).toEqual([[]]);
  });

  it("turns its loading icon while the file is being opened", async () => {
    unlock.mockReturnValue(new Promise(() => {}));
    mountPrompt();
    await submit();
    expect(w.find(".office-password-busy").exists()).toBe(true);
    const turning = /\.office-password-busy \{[^}]*animation: ([\w-]+) [^}]*infinite;/.exec(source)?.[1];
    expect(source).toContain(`@keyframes ${turning} {`);
  });

  it.each([
    [new Error("crypto_wrong_password: no"), "Wrong password. Try again."],
    ["crypto_unsupported: agile", "This file's kind of password protection is not supported yet."],
    [{ any: "thing" }, "This file could not be opened."],
  ])("says why the file stays closed, in its own words", async (refusal, said) => {
    mountPrompt();
    unlock.mockRejectedValueOnce(refusal);
    await submit();
    expect($("error").text()).toBe(said);
    expect(w.emitted("unlocked")).toBeUndefined();
    await submit();
    expect($("error").exists()).toBe(false);
    expect(w.emitted("unlocked")).toHaveLength(1);
  });

  it("Cancel leaves a note that asks again, with an empty field", async () => {
    mountPrompt();
    await $("input").setValue(SECRET);
    await $("cancel").trigger("click");
    expect($("prompt").exists()).toBe(false);
    expect($("locked").text()).toContain("not opened");
    await $("retry").trigger("click");
    expect(input().value).toBe("");
    expect(unlock).not.toHaveBeenCalled();
  });

  it("the password is in no event, log, text, attribute or storage, and the field is empty after every end", async () => {
    const logs = (["log", "info", "warn", "error", "debug"] as const).map((k) => vi.spyOn(console, k).mockImplementation(() => {}));
    const stored = vi.spyOn(Storage.prototype, "setItem");
    const events: unknown[] = [];
    const warned: unknown[] = [];
    const config = { errorHandler: (e: unknown) => void warned.push(e), warnHandler: (...a: unknown[]) => void warned.push(a[0], a[2]) };
    const seen: string[] = [];
    const look = () => seen.push(document.body.innerHTML);

    const ends: Array<[string, () => Promise<unknown> | void, unknown]> = [
      ["opened", () => submit(), undefined],
      ["refused, the host repeats the password", () => submit(), new Error(`crypto_wrong_password: ${SECRET} is wrong`)],
      ["refused with something else", () => submit(), { password: SECRET }],
      ["cancelled", async () => (await $("input").setValue(SECRET), await $("cancel").trigger("click")), undefined],
      ["closed", async () => void (await $("input").setValue(SECRET)), undefined],
    ];
    for (const [name, end, refusal] of ends) {
      w = mount(PasswordPrompt, { props: { unlock }, attachTo: document.body, global: { config } });
      if (refusal) unlock.mockRejectedValueOnce(refusal);
      const field = input();
      await end();
      look();
      const emitted = w.emitted();
      w.unmount();
      expect(field.value, name).toBe("");
      // Native events carry the field, not its text.
      const said = Object.values(emitted).flat(2).map((v) => (v instanceof Event ? v.type + (v as InputEvent).data : JSON.stringify(v)));
      events.push(...said);
      look();
    }
    const all = JSON.stringify([seen, events, warned.map(String), logs.map((l) => l.mock.calls.map(String)), stored.mock.calls]);
    expect(all).not.toContain(SECRET);
    expect(unlock.mock.calls).toEqual([[SECRET], [SECRET], [SECRET]]);
  });

  it("closed while the host still tries it, it tells nobody", async () => {
    let fail!: (e: unknown) => void;
    unlock.mockReturnValue(new Promise((_, r) => (fail = r)));
    const logs = vi.spyOn(console, "error").mockImplementation(() => {});
    mountPrompt();
    await submit();
    w.unmount();
    fail(new Error(SECRET));
    await flushPromises();
    expect(logs).not.toHaveBeenCalled();
    expect(w.emitted("unlocked")).toBeUndefined();
  });

  it("speaks the host's language, or its own texts", () => {
    const Host = defineComponent({
      setup() {
        provideOfficeI18n(ref("vi"));
        return () => h(PasswordPrompt, { unlock });
      },
    });
    w = mount(Host);
    expect(w.text()).toContain("File có mật khẩu");
    w.unmount();
    mountPrompt({ text: (k: string) => `<${k}>` });
    expect(w.text()).toContain("<office_password_title>");
  });
});
