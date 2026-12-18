import { describe, expect, it } from "vitest";
import { createApp, defineComponent, h, ref } from "vue";
import { mount } from "@vue/test-utils";
import { provideOfficeI18n, useOfficeI18n } from ".";

const Probe = defineComponent({
  setup() {
    const { t, locale } = useOfficeI18n();
    return () => h("span", `${locale.value}:${t("help_tip_label")}`);
  },
});

describe("office i18n", () => {
  it("falls back to English without a provider", () => {
    expect(mount(Probe).text()).toBe("en:More info");
  });

  it("follows a locale ref and its language, with host overrides", async () => {
    const locale = ref("vi-VN");
    const Root = defineComponent({
      setup() {
        provideOfficeI18n(locale, { ja: { help_tip_label: "詳しい説明" } });
        return () => h(Probe);
      },
    });
    const wrapper = mount(Root);
    expect(wrapper.text()).toBe("vi-VN:Giải thích thêm");
    locale.value = "ja";
    await wrapper.vm.$nextTick();
    expect(wrapper.text()).toBe("ja:詳しい説明");
    locale.value = "fr";
    await wrapper.vm.$nextTick();
    expect(wrapper.text()).toBe("fr:More info");
  });

  it("can be provided app-wide", () => {
    const app = createApp(Probe);
    provideOfficeI18n("vi", {}, app);
    const el = document.createElement("div");
    app.mount(el);
    expect(el.textContent).toBe("vi:Giải thích thêm");
    app.unmount();
  });

  it("fills {name} placeholders and leaves unknown ones", () => {
    const Params = defineComponent({
      setup() {
        const { t } = useOfficeI18n();
        return () => h("span", [t("sheet_delete_title", { name: "Q1" }), "|", t("find_count", { n: 2 })].join(""));
      },
    });
    expect(mount(Params).text()).toBe("Delete sheet “Q1”?|2/{total}");
  });
});
