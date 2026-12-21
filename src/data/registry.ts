// What other apps offer, from the official `registry` provider, as rows of
// the launcher: Tessela apps' [[intents]], and what desktop entries declare
// (`[Desktop Action …]`, the URL schemes they open). An intent runs in the
// app that offers it, with that app's permissions; a desktop one launches the
// app.
// Needs the capability "provider:registry".

import type { Item } from "./farol";

export interface Intent {
  app: string;
  /** The app's `id` (a desktop entry's is its file name without `.desktop`). */
  id: string;
  name: string;
  title: string;
  /** Parameter → type ("string", "number", "boolean"). */
  params: Record<string, string>;
  /** "tessela" (a manifest) or "desktop" (a .desktop file). */
  source?: string;
  /** "intent", "action", "open-file" or "open-url". */
  kind?: string;
  appName?: string;
  /** An image source, "" when the app has none. */
  icon?: string;
  /** MIME types (open-file) or URL schemes (open-url). */
  types?: string[];
}

const registry = provider("registry");

export const intents = () => registry.subscribe<Intent[]>("intents")() ?? [];

const PREFIX = "intent:";
export const isIntent = (item: Item) => item.id.startsWith(PREFIX);

const key = (i: Intent) => `${PREFIX}${i.source ?? "tessela"}/${i.app}/${i.name}`;

const row = (i: Intent): Item => {
  const action = { id: "run", title: "executar", key: "enter" };
  if (i.kind === "open-url")
    return { id: key(i), title: `Abrir em ${i.appName}`, subtitle: "link", icon: i.icon || "ph:link", actions: [action] };
  if (i.source === "desktop")
    return { id: key(i), title: i.title, subtitle: i.appName, icon: i.icon || "ph:lightning", actions: [action] };
  return { id: key(i), title: i.title, subtitle: i.app, icon: "ph:lightning", actions: [action] };
};

/** The URL scheme the text starts with, lowercased ("https"), if it is a URL. */
const scheme = (t: string) => /^([a-z][a-z0-9+.-]*):\S/i.exec(t)?.[1].toLowerCase();

/**
 * Intents the text asks for: its words appear in the title, or it starts with
 * the whole title, followed by the one parameter ("abrir pasta ~/Downloads").
 * More parameters need a form, which the launcher does not have: those don't
 * show. A desktop action matches its app's name too ("firefox priv"); a URL
 * is offered to every app that opens its scheme. Opening a file is left to
 * the apps that show files.
 */
export function matching(text: string): { item: Item; named: boolean }[] {
  const t = text.trim().toLowerCase();
  if (t === "") return [];
  const url = /\s/.test(t) ? undefined : scheme(t);
  const words = t.split(/\s+/);
  const out: { item: Item; named: boolean }[] = [];
  for (const i of intents()) {
    if (i.kind === "open-file") continue;
    if (i.kind === "open-url") {
      if (url && url !== "file" && i.types?.includes(url)) out.push({ item: row(i), named: true });
      continue;
    }
    if (Object.keys(i.params).length > 1) continue;
    const title = i.title.toLowerCase();
    if (i.kind === "action") {
      const hay = `${(i.appName ?? "").toLowerCase()} ${title}`;
      if (words.every((w) => hay.includes(w))) out.push({ item: row(i), named: false });
      continue;
    }
    if (t === title || t.startsWith(`${title} `)) out.push({ item: row(i), named: true });
    else if (title.includes(t)) out.push({ item: row(i), named: false });
  }
  return out;
}

export interface Outcome {
  /** Put this in the field: the argument is missing. */
  ask?: string;
  error?: string;
  done?: boolean;
}

export function run(item: Item, text: string, done: (o: Outcome) => void) {
  const i = intents().find((x) => key(x) === item.id);
  if (!i) return done({ error: "esta ação não existe mais" });
  const params: Record<string, unknown> = {};
  const [param, type] = Object.entries(i.params)[0] ?? [];
  if (i.kind === "open-url") params.url = text.trim();
  else if (param) {
    const value = text.trim().slice(i.title.length).trim();
    const named = text.trim().toLowerCase().startsWith(i.title.toLowerCase());
    if (!named || value === "") return done({ ask: `${i.title} `, error: `falta ${param}` });
    params[param] = type === "number" ? Number(value) : type === "boolean" ? value === "true" : value;
  }
  registry.call("run", { app: i.app, name: i.name, params, source: i.source ?? "tessela" }, (r) =>
    done(r.ok ? { done: true } : { error: r.error }),
  );
}
