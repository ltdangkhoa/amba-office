/** Whether an element stands in the dark theme. The stylesheet follows `data-theme` or `.dark` by itself; a canvas has to be told. */
import { onBeforeUnmount, onMounted, ref, type Ref } from "vue";

const THEMED = "[data-theme='dark'], [data-theme='light'], .dark, .light";
const isDark = (el: Element) => !!el.closest(THEMED)?.matches("[data-theme='dark'], .dark");

export function useDarkMode(el: Readonly<Ref<HTMLElement | null>>): Readonly<Ref<boolean>> {
  const dark = ref(isDark(document.documentElement));
  const observer = new MutationObserver(read);
  function read() {
    if (el.value) dark.value = isDark(el.value);
  }
  onMounted(() => {
    read();
    for (let at: Element | null = el.value; at; at = at.parentElement) observer.observe(at, { attributes: true, attributeFilter: ["class", "data-theme"] });
  });
  onBeforeUnmount(() => observer.disconnect());
  return dark;
}
