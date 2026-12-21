// Other apps' search providers (GNOME Shell's and KRunner's: Calculator,
// Files, Settings, Characters...), from the official `search` provider, as
// sections of the launcher. What is typed goes to them after a short pause,
// not when it is one of farol's own modes ("= 2+2", ": smile"...).
// Needs the capability "provider:search".

import type { Item, Section } from "./farol";

interface Hit {
  id: string;
  name: string;
  description?: string;
  /** An image source. */
  icon?: string;
}

interface Found {
  /** "gnome:<file>" or "krunner:<file>". */
  provider: string;
  name: string;
  icon: string;
  hits: Hit[];
}

const search = provider("search");

const PREFIX = "found:";
/** Milliseconds of quiet before asking: each question wakes other apps. */
const DELAY = 180;
const MIN_LENGTH = 2;
const MODES = "=:>/!?";

export const isFound = (item: Item) => item.id.startsWith(PREFIX);

/** What a row stands for, by item id; rebuilt with each answer. */
const hits = new Map<string, { provider: string; id: string; text: string }>();

const found = signal<{ text: string; sections: Section[] }>({ text: "", sections: [] });
let pending = "";
let cancel = () => {};

function section(f: Found, text: string): Section {
  const gnome = f.provider.startsWith("gnome:");
  const items = f.hits.map((h): Item => {
    const id = `${PREFIX}${f.provider}/${h.id}`;
    hits.set(id, { provider: f.provider, id: h.id, text });
    const actions = [{ id: "open", title: "abrir", key: "enter" }];
    if (gnome) actions.push({ id: "launch", title: `buscar em ${f.name}`, key: "ctrl+enter" });
    return { id, title: h.name, subtitle: h.description || f.name, icon: h.icon || f.icon || "ph:magnifying-glass", actions };
  });
  return { provider: "search", title: f.name, items };
}

/**
 * Other apps' sections for `text`. The first read of a new text asks, after
 * a pause; until the answer, typing on keeps the last one in view.
 */
export function sections(text: string): Section[] {
  const t = text.trim();
  const now = found();
  if (now.text === t) return now.sections;
  if (pending !== t) {
    pending = t;
    cancel();
    const skip = t.length < MIN_LENGTH || MODES.includes(t[0]);
    cancel = after(skip ? 0 : DELAY, () => {
      if (skip) return found.set({ text: t, sections: [] });
      search.call<Found[]>("query", { text: t }, (r) => {
        if (pending !== t) return;
        hits.clear();
        found.set({ text: t, sections: r.ok ? r.value.map((f) => section(f, t)) : [] });
      });
    });
  }
  return now.text !== "" && t.startsWith(now.text) ? now.sections : [];
}

export function run(item: Item, action: string, done: (o: { error?: string; done?: boolean }) => void) {
  const h = hits.get(item.id);
  if (!h) return done({ error: "este resultado não existe mais" });
  const reply = (r: CallResult) => done(r.ok ? { done: true } : { error: r.error });
  if (action === "launch") search.call("launch", { provider: h.provider, text: h.text }, reply);
  else search.call("activate", { provider: h.provider, id: h.id, text: h.text }, reply);
}
