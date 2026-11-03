// What other apps offer (their manifests' [[intents]]), from the official
// `registry` provider, as rows of the launcher. An intent runs in the app that
// offers it, with that app's permissions.
// Needs the capability "provider:registry".

import type { Item } from "./farol";

export interface Intent {
  app: string;
  /** The app's `id`. */
  id: string;
  name: string;
  title: string;
  /** Parameter → type ("string", "number", "boolean"). */
  params: Record<string, string>;
}

const registry = provider("registry");

export const intents = () => registry.subscribe<Intent[]>("intents")() ?? [];

const PREFIX = "intent:";
export const isIntent = (item: Item) => item.id.startsWith(PREFIX);

const row = (i: Intent): Item => ({
  id: `${PREFIX}${i.app}/${i.name}`,
  title: i.title,
  subtitle: i.app,
  icon: "ph:lightning",
  actions: [{ id: "run", title: "executar", key: "enter" }],
});

/**
 * Intents the text asks for: its words appear in the title, or it starts with
 * the whole title, followed by the one parameter ("abrir pasta ~/Downloads").
 * More parameters need a form, which the launcher does not have: those don't
 * show.
 */
export function matching(text: string): { item: Item; named: boolean }[] {
  const t = text.trim().toLowerCase();
  if (t === "") return [];
  const out: { item: Item; named: boolean }[] = [];
  for (const i of intents()) {
    if (Object.keys(i.params).length > 1) continue;
    const title = i.title.toLowerCase();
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
  const i = intents().find((x) => `${PREFIX}${x.app}/${x.name}` === item.id);
  if (!i) return done({ error: "esta ação não existe mais" });
  const params: Record<string, unknown> = {};
  const [param, type] = Object.entries(i.params)[0] ?? [];
  if (param) {
    const value = text.trim().slice(i.title.length).trim();
    const named = text.trim().toLowerCase().startsWith(i.title.toLowerCase());
    if (!named || value === "") return done({ ask: `${i.title} `, error: `falta ${param}` });
    params[param] = type === "number" ? Number(value) : type === "boolean" ? value === "true" : value;
  }
  registry.call("run", { app: i.app, name: i.name, params }, (r) =>
    done(r.ok ? { done: true } : { error: r.error }),
  );
}
