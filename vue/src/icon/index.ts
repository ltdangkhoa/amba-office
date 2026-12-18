import { defineComponent, h, type PropType } from "vue";
import { addCollection, Icon as OfflineIcon, type IconifyIcon, type IconifyJSON } from "@iconify/vue/offline";
import { BUILTIN_ICONS, DEFAULT_FALLBACK_ICON } from "./builtin";

/**
 * Offline Iconify icons. Only registered collections render: the offline build of @iconify/vue
 * has no API module, so drawing an icon never makes a network request. The package registers the
 * few icons its own components use; the host registers its own subset (for example a build-time
 * bundle of the icons its sources name) with `registerIconCollections` before mounting.
 */
const knownIcons = new Set<string>();
let fallbackIcon = DEFAULT_FALLBACK_ICON;

/** Registers Iconify collections, and optionally replaces the fallback icon. Safe to call again. */
export function registerIconCollections(collections: IconifyJSON[], options: { fallback?: string } = {}): void {
  for (const collection of collections) {
    addCollection(collection);
    for (const name of Object.keys(collection.icons)) knownIcons.add(`${collection.prefix}:${name}`);
    for (const name of Object.keys(collection.aliases ?? {})) knownIcons.add(`${collection.prefix}:${name}`);
  }
  if (options.fallback) fallbackIcon = options.fallback;
}

registerIconCollections([BUILTIN_ICONS]);

/** The icon drawn for names that are not registered. */
export function getFallbackIcon(): string {
  return fallbackIcon;
}

const warned = new Set<string>();

/** Maps a name that is not registered (e.g. from data) to the fallback icon. */
export function resolveIconName(name: string | null | undefined): string {
  if (name && knownIcons.has(name)) return name;
  if (import.meta.env?.DEV && name && !warned.has(name)) {
    warned.add(name);
    console.warn(`[icons] "${name}" is not registered; rendering ${fallbackIcon}.`);
  }
  return fallbackIcon;
}

export function isRegisteredIcon(name: string): boolean {
  return knownIcons.has(name);
}

export const Icon = defineComponent({
  // Named "Icon" so test stubs (`stubs: { Icon: ... }`) match.
  name: "Icon",
  inheritAttrs: false,
  props: {
    icon: { type: [String, Object] as PropType<string | IconifyIcon | null | undefined>, default: undefined },
  },
  setup(props, { attrs }) {
    return () =>
      h(OfflineIcon, {
        ...attrs,
        icon: typeof props.icon === "object" && props.icon ? props.icon : resolveIconName(props.icon),
      });
  },
});
