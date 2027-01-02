<script lang="ts">
import { reactive } from "vue";
import { type WordCommentBox, type WordUnsent, useWordPort } from "./port";

/** Replies being written, by file and comment: one under way ends in the same place. */
const sending = reactive(new Set<string>());

/** The new comment of one view, while its margin is hidden too. */
interface Draft {
  file: string;
  sending: boolean;
  /** `BEHIND` was typed while `sent` was being written: it goes to the reply box of that comment, none of `known`. */
  behind: { sent: string; known: Set<string> } | null;
}
const drafts = new WeakMap<object, Draft>();
const BEHIND: WordCommentBox = { kind: "reply", key: "behind" };

/** The texts of a host without `WordPort.unsent`: as long as the window lives. */
const texts = reactive(new Map<string, string>());
const inMemory = (file: string): WordUnsent => {
  const id = (b: WordCommentBox) => JSON.stringify([file, b.kind, b.key]);
  const read = (b: WordCommentBox) => texts.get(id(b)) ?? "";
  const keep = (b: WordCommentBox, text: string) => void (text ? texts.set(id(b), text) : texts.delete(id(b)));
  function move(from: WordCommentBox, to: WordCommentBox) {
    // Nobody offers the other text to be copied: it stays before this one.
    if (read(from)) keep(to, [read(to), read(from)].filter(Boolean).join("\n"));
    keep(from, "");
  }
  return { read, keep, move, only: () => {} };
};

/** What is left of `now` once the file has `sent`. */
const behindSent = (now: string, sent: string) => (now.startsWith(sent) ? now.slice(sent.length) : now);
</script>

<script setup lang="ts">
/**
 * The comment margin of the Word page view: one card per thread beside the pages,
 * scrolled with them, at the top `tops` gives (aligned to its range, never overlapping). A card
 * shows author, date, text and replies; a click focuses it and selects its range. The user
 * replies, resolves or reopens, and opens the card's menu (the host's own entries,
 * delete); a read-only file shows the cards only. The new comment's card (`draft`) has an input and
 * shows the words that it is on. What is typed there belongs to their paragraph (`place`).
 */
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { Icon } from "../icon";
import type { WordTextKey } from "./wordMessages";
import { writableText } from "./typingModel";
import { cardsNear, commentDate, type CommentThread } from "./commentCards";
import type { CommentPlace } from "./commentPlace";

const props = defineProps<{
  threads: CommentThread[];
  /** What the text typed to each comment is kept by, by the comment's number (`replyKeys`); `whole`: the file is read to its end. */
  replies: { keys: Map<string, string>; whole: boolean };
  /** Card tops in the scrolled content, px (`draft` for the new comment). */
  tops: Map<string, number>;
  active: string | null;
  draft: boolean;
  /** The new comment's paragraph. */
  place: CommentPlace | null;
  canWrite: boolean;
  scrollTop: number;
  height: number;
  /** `@add` and `@reply` as props, for their answer: whether the file has the text. */
  onAdd?: (text: string) => Promise<boolean>;
  onReply?: (id: string, text: string) => Promise<boolean>;
}>();

const emit = defineEmits<{
  (e: "select", id: string): void;
  (e: "cancel"): void;
  (e: "resolve", id: string, done: boolean): void;
  (e: "menu", thread: CommentThread, x: number, y: number): void;
  (e: "measured", id: string, height: number): void;
}>();

const port = useWordPort<WordTextKey>();
const { t, file } = port;
/** What is typed and not sent: another card, a hidden margin, another file or a closed view keeps it. */
const unsent = () => port.unsent?.() ?? inMemory(file.key());
/** The view's own, begun anew for another file. */
function draftOf(): Draft {
  let d = drafts.get(port);
  if (d?.file !== file.key()) drafts.set(port, (d = reactive<Draft>({ file: file.key(), sending: false, behind: null })));
  return d;
}
const entry = computed(draftOf);
/** The text belongs to its paragraph: a comment begun on another one has a box of its own. */
const newBox = (c: CommentPlace): WordCommentBox => ({ kind: "comment", key: c.key, words: c.words });
const newText = computed({
  get: () => (props.place ? unsent().read(newBox(props.place)) : ""),
  set: (text) => props.place && unsent().keep(newBox(props.place), text),
});
const root = ref<HTMLElement | null>(null);
const draftInput = ref<HTMLTextAreaElement | null>(null);

watch(
  () => props.draft,
  async (on) => {
    if (on) {
      await nextTick();
      draftInput.value?.focus();
    }
  },
  { immediate: true },
);

/** The cards in the page: a file can have 20,000 comments. */
const cards = computed(() => cardsNear(props.threads, props.tops, props.scrollTop, props.active));

const replyKey = ({ root }: CommentThread) => props.replies.keys.get(root.id) ?? root.id;
const boxOf = (th: CommentThread): WordCommentBox => ({ kind: "reply", key: replyKey(th), author: th.root.author });
const sendKey = (box: WordCommentBox) => `${file.key()} ${box.key}`;
const replyOf = (th: CommentThread) => ({ text: unsent().read(boxOf(th)), sending: sending.has(sendKey(boxOf(th))) });
const typeReply = (th: CommentThread, text: string) => unsent().keep(boxOf(th), text);

const watched = new Set<Element>();
const observer = typeof ResizeObserver !== "undefined" ? new ResizeObserver((es) => es.forEach(({ target }) => measure(target as HTMLElement))) : null;
function measure(el: HTMLElement) {
  if (el.isConnected) return emit("measured", el.dataset.card ?? "", el.offsetHeight);
  // Scrolled out of the page: its card keeps the height it had.
  observer?.unobserve(el);
  watched.delete(el);
}
function track(el: unknown) {
  if (el instanceof Element && observer && !watched.has(el)) {
    watched.add(el);
    observer.observe(el);
  }
}
let closed = false;
onBeforeUnmount(() => {
  closed = true;
  observer?.disconnect();
});

/** Sends the new comment. Its text goes once the file has it; what was typed meanwhile moves to its reply box. */
async function submitDraft() {
  const d = draftOf();
  const card = props.place;
  const box = unsent();
  const sent = card ? box.read(newBox(card)) : "";
  if (!card || !sent.trim() || d.sending || !props.onAdd) return;
  const known = new Set(props.threads.map((x) => x.root.id));
  d.sending = true;
  try {
    if (!(await props.onAdd(sent))) return;
    const text = behindSent(box.read(newBox(card)), sent);
    box.keep(newBox(card), text);
    // The file may be open again, with other text in that box.
    if (closed) return;
    await nextTick();
    // Another comment was begun on the same paragraph meanwhile, and this is its text.
    if (props.place && props.place.id !== card.id && props.place.key === card.key) return;
    box.keep(newBox(card), "");
    if (!text.trim()) return;
    box.keep(BEHIND, text);
    d.behind = { sent, known };
  } finally {
    d.sending = false;
  }
}
function cancelDraft() {
  if (props.place) unsent().keep(newBox(props.place), "");
  emit("cancel");
}
watch(
  () => [props.threads, entry.value.behind] as const,
  async ([threads, behind]) => {
    const th = behind && threads.find((x) => !behind.known.has(x.root.id) && x.root.text.trim() === writableText(behind.sent).trim());
    if (!behind || !th) return;
    const box = unsent();
    const text = box.read(BEHIND);
    draftOf().behind = null;
    typeReply(th, text);
    box.keep(BEHIND, "");
    await nextTick();
    if (document.activeElement === document.body) root.value?.querySelector<HTMLElement>(".wcm-reply textarea")?.focus();
  },
  { immediate: true },
);
// The pages are those of the file shown once its comments are read: a file key that changed before says nothing.
function dropStrays() {
  if (!props.replies.whole) return;
  const keys = [...props.replies.keys.values(), ...(draftOf().behind ? [BEHIND.key] : [])];
  // A reply under way still empties the box that it was sent from.
  unsent().only("reply", (key) => keys.includes(key) || sending.has(sendKey({ kind: "reply", key })));
}
watch(() => props.replies, dropStrays, { immediate: true });
/** Sends the reply. Its text goes once the file has it, without what was typed behind it meanwhile. */
async function submitReply(th: CommentThread) {
  const { text, sending: under } = replyOf(th);
  if (!text.trim() || under || !props.onReply) return;
  const [texts, box] = [unsent(), boxOf(th)];
  const [key, own] = [sendKey(box), file.key()];
  sending.add(key);
  let written = false;
  try {
    written = await props.onReply(th.root.id, text);
  } finally {
    if (written) texts.keep(box, behindSent(texts.read(box), text));
    sending.delete(key);
    // A closed view knows the comments of then only.
    if (!closed && file.key() === own) dropStrays();
  }
}
/** ⌘Enter / Ctrl+Enter sends, Escape cancels the new comment. */
function onKey(e: KeyboardEvent, send: () => void, cancel?: () => void) {
  e.stopPropagation();
  if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
    e.preventDefault();
    send();
  } else if (e.key === "Escape" && cancel) {
    e.preventDefault();
    cancel();
  }
}
function menu(th: CommentThread, e: MouseEvent) {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  emit("menu", th, r.left, r.bottom);
}
</script>

<template>
  <aside ref="root" class="wcm" data-testid="word-comment-margin" :aria-label="t('wcm_title')">
    <div class="wcm-track" :style="{ height: `${height}px`, transform: `translateY(${-scrollTop}px)` }">
      <div v-if="draft" :ref="track" class="wcm-card active" data-card="draft" data-testid="word-comment-draft" :style="{ top: `${tops.get('draft') ?? 0}px` }">
        <p v-if="place?.words" class="wcm-quote" data-testid="word-comment-draft-words" :title="place.words">“{{ place.words }}”</p>
        <textarea
          ref="draftInput"
          v-model="newText"
          class="wcm-input"
          rows="3"
          data-testid="word-comment-draft-input"
          :placeholder="t('wcm_placeholder')"
          @keydown="onKey($event, submitDraft, cancelDraft)"
        />
        <div class="wcm-row">
          <span class="ao:grow" />
          <button type="button" class="wcm-act" data-testid="word-comment-cancel" @click="cancelDraft">{{ t("btn_cancel") }}</button>
          <button type="button" class="wcm-act primary" :disabled="!newText.trim() || entry.sending" data-testid="word-comment-submit" @click="submitDraft">{{ t("wcm_post") }}</button>
        </div>
      </div>
      <div
        v-for="th in cards"
        :key="th.root.id"
        :ref="track"
        class="wcm-card"
        :class="{ active: th.root.id === active, done: th.root.done }"
        :data-card="th.root.id"
        data-testid="word-comment-card"
        :data-comment="th.root.id"
        :style="{ top: `${tops.get(th.root.id) ?? 0}px` }"
        @click="emit('select', th.root.id)"
      >
        <div v-for="(c, k) in [th.root, ...th.replies]" :key="c.id" class="wcm-comment" :class="{ reply: k > 0 }" :data-testid="k ? 'word-comment-reply' : undefined">
          <div class="wcm-row">
            <span class="wcm-avatar" :title="c.author">{{ c.initials || "?" }}</span>
            <span class="wcm-author">{{ c.author }}</span>
            <span class="ao:grow" />
            <template v-if="k === 0">
              <span v-if="th.root.done" class="wcm-badge" data-testid="word-comment-done">{{ t("wcm_done") }}</span>
              <button
                v-if="canWrite"
                type="button"
                class="wcm-btn"
                :title="t(th.root.done ? 'wcm_reopen' : 'wcm_resolve')"
                :aria-label="t(th.root.done ? 'wcm_reopen' : 'wcm_resolve')"
                data-testid="word-comment-resolve"
                @click.stop="emit('resolve', th.root.id, !th.root.done)"
              >
                <Icon :icon="th.root.done ? 'mdi:restore' : 'mdi:check'" width="14" />
              </button>
              <button type="button" class="wcm-btn" :title="t('wcm_menu')" :aria-label="t('wcm_menu')" data-testid="word-comment-menu" @click.stop="menu(th, $event)">
                <Icon icon="mdi:dots-horizontal" width="14" />
              </button>
            </template>
          </div>
          <div class="wcm-date">{{ commentDate(c.date) }}</div>
          <p class="wcm-text">{{ c.text }}</p>
        </div>
        <div v-if="canWrite && th.root.id === active && !th.root.done" class="wcm-reply" @click.stop>
          <textarea
            :value="replyOf(th).text"
            class="wcm-input"
            rows="1"
            data-testid="word-comment-reply-input"
            :placeholder="t('wcm_reply_placeholder')"
            @input="typeReply(th, ($event.target as HTMLTextAreaElement).value)"
            @keydown="onKey($event, () => submitReply(th))"
          />
          <button type="button" class="wcm-act primary" :disabled="!replyOf(th).text.trim() || replyOf(th).sending" data-testid="word-comment-reply-send" @click="submitReply(th)">{{ t("wcm_reply") }}</button>
        </div>
      </div>
    </div>
  </aside>
</template>

<style scoped>
.wcm {
  position: relative;
  width: 260px;
  flex: 0 0 260px;
  overflow: hidden;
  background: var(--ao-color-muted);
  border-left: 1px solid var(--ao-color-border);
  font-size: 12px;
}

.wcm-track {
  position: relative;
}

.wcm-card {
  position: absolute;
  left: 8px;
  right: 8px;
  padding: 6px 8px;
  border-radius: 8px;
  border: 1px solid var(--ao-color-border);
  background: var(--ao-color-card);
  cursor: pointer;
  transition: top 0.12s ease-out;
}

.wcm-card.active {
  border-color: var(--ao-color-primary);
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.12);
}

.wcm-card.done {
  opacity: 0.65;
}

.wcm-comment.reply {
  margin-top: 6px;
  padding-top: 6px;
  border-top: 1px solid var(--ao-color-border);
}

.wcm-row {
  display: flex;
  align-items: center;
  gap: 4px;
}

.wcm-avatar {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 20px;
  height: 20px;
  padding: 0 3px;
  border-radius: 10px;
  background: var(--ao-color-primary);
  color: var(--ao-color-card);
  font-size: 12px;
  font-weight: 600;
}

.wcm-author {
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wcm-date,
.wcm-badge {
  color: var(--ao-color-muted-foreground);
}

.wcm-text {
  margin: 2px 0 0;
  white-space: pre-wrap;
  word-break: break-word;
}

.wcm-quote {
  margin: 0 0 4px;
  color: var(--ao-color-muted-foreground);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wcm-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: 5px;
  color: var(--ao-color-muted-foreground);
}

.wcm-btn:hover {
  color: var(--ao-color-foreground);
  background: var(--ao-color-muted);
}

.wcm-input {
  width: 100%;
  resize: vertical;
  padding: 4px 6px;
  border-radius: 6px;
  border: 1px solid var(--ao-color-border);
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  font-size: 12px;
}

.wcm-reply {
  display: flex;
  gap: 4px;
  align-items: flex-end;
  margin-top: 6px;
}

.wcm-act {
  padding: 2px 8px;
  border-radius: 6px;
  border: 1px solid var(--ao-color-border);
  color: var(--ao-color-foreground);
  white-space: nowrap;
}

.wcm-act.primary {
  background: var(--ao-color-primary);
  border-color: var(--ao-color-primary);
  color: var(--ao-color-card);
}

.wcm-act:disabled {
  opacity: 0.5;
}
</style>
