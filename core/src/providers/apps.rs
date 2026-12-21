//! Installed applications: desktop entries, `.app` bundles, Start menu.
//!
//! An entry with a Tessela sidecar (tessela's docs/adr/0035) starts through
//! the `registry` provider, as `tessela open <sidecar>` does: in its
//! sidecar's scope, with what the sidecar adds. The provider runs beside this
//! service, for the launcher surface's `provider:registry`; where it does not
//! answer, the entry starts as it says.
//!
//! A sidecar of a terminal program with no entry (`[native] command`, with
//! `terminal`) is listed by its name, for as long as the registry names it.
//!
//! A sidecar from a catalog for an app installed here (the registry's
//! `suggestions`, tessela's docs/adr/0035 layer 3) is one line more, found by
//! that app's name: "Integração: …". Enter opens a terminal where `tessela
//! catalog install` shows what it reaches and asks; nothing is installed
//! from here.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::SystemTime;

use crate::db::Db;
use crate::engine::Provider;
use crate::item::{Action, Item, Outcome, Preview};
use crate::platform::{self, App};

pub struct Apps {
    db: Db,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    stamp: Option<SystemTime>,
    /// What the platform has installed.
    found: Vec<App>,
    /// Sidecars with no entry, standing in for one: see [`for_command`].
    commands: Vec<App>,
    /// Sidecars from a catalog, to install: see [`for_suggestion`].
    suggestions: Vec<App>,
    items: Rc<Vec<Item>>,
    apps: HashMap<String, App>,
    /// Entry id (without `.desktop`) → the sidecar that starts it.
    sidecars: HashMap<String, String>,
}

impl State {
    fn rebuild(&mut self) {
        let all = || self.found.iter().chain(&self.commands).chain(&self.suggestions);
        self.items = Rc::new(all().map(item).collect());
        self.apps = all().map(|a| (a.id.clone(), a.clone())).collect();
    }
}

fn item(a: &App) -> Item {
    if a.id.starts_with(SUGGESTION) {
        return Item {
            id: format!("apps:{}", a.id),
            title: a.name.clone(),
            subtitle: a.comment.clone(),
            icon: a.icon.clone(),
            keywords: a.keywords.clone(),
            actions: vec![
                Action::new("open", "ver e instalar", "enter"),
                Action::new("dismiss", "não sugerir", "ctrl+d"),
            ],
            ..Item::default()
        };
    }
    Item {
        id: format!("apps:{}", a.id),
        title: a.name.clone(),
        subtitle: a.comment.clone(),
        icon: a.icon.clone(),
        keywords: a.keywords.clone(),
        actions: vec![
            Action::new("open", "abrir", "enter"),
            Action::new("copy", "copiar comando", "ctrl+c"),
        ],
        ..Item::default()
    }
}

/// The entry a sidecar of a terminal program stands in for. Its id cannot be
/// a desktop entry's (they end in `.desktop`), a bundle's or a shortcut's
/// (paths); it starts by `tessela open` when the registry is gone.
fn for_command(app: &str, program: &str) -> App {
    App {
        id: format!("tessela:{app}"),
        name: app.to_string(),
        comment: "no terminal".into(),
        keywords: program.to_string(),
        icon: "icon:utilities-terminal".into(),
        exec: vec!["tessela".into(), "open".into(), app.to_string()],
        ..App::default()
    }
}

/// The id of a suggestion: not an entry's, a bundle's, a shortcut's or a
/// sidecar's.
const SUGGESTION: &str = "catalog:";

/// A catalog's sidecar for an app here, as a line that installs it. Found by
/// the name of the app it is for, which `found` has when it is an entry.
fn for_suggestion(s: &registry::Suggestion, found: &[App]) -> App {
    let (key, value) = s.target.iter().next().map(|(k, v)| (k.as_str(), v.as_str())).unwrap_or_default();
    let of = match key {
        "desktop" | "flatpak" => found.iter().find(|a| a.id.trim_end_matches(".desktop") == value).map(|a| a.name.as_str()),
        _ => None,
    };
    let comment = if s.offers.is_empty() { format!("para {}", of.unwrap_or(value)) } else { s.offers.join(" · ") };
    App {
        id: format!("{SUGGESTION}{}", s.id),
        name: format!("Integração: {}", s.title),
        comment,
        keywords: format!("{} {value} {} integração sidecar tessela", of.unwrap_or_default(), s.title),
        icon: "ph:puzzle-piece".into(),
        exec: ["tessela", "catalog", "install", "--wait", s.id.as_str()].map(String::from).to_vec(),
        terminal: true,
        ..App::default()
    }
}

impl Apps {
    pub fn new(db: Db) -> Self {
        let me = Self { db, state: RefCell::default() };
        me.scan();
        me
    }

    fn scan(&self) {
        let stamp = platform::apps_stamp();
        if self.state.borrow().stamp == Some(stamp) {
            return;
        }
        let mut state = self.state.borrow_mut();
        state.found = platform::apps();
        state.stamp = Some(stamp);
        state.rebuild();
    }

    /// The app a window belongs to, by its class: the declared
    /// `StartupWMClass`, else an entry id or reverse-DNS tail equal to it
    /// (`dev.zed.Zed` → `dev.zed.Zed.desktop`, `firefox` → `firefox.desktop`).
    pub fn for_window(&self, class: &str) -> Option<(String, String)> {
        let class = class.to_lowercase();
        let state = self.state.borrow();
        let stem = |id: &str| id.trim_end_matches(".desktop").to_lowercase();
        let tail = |id: &str| stem(id).rsplit('.').next().unwrap_or_default().to_string();
        let found = state
            .found
            .iter()
            .find(|a| a.wm_class.to_lowercase() == class)
            .or_else(|| state.found.iter().find(|a| stem(&a.id) == class))
            .or_else(|| state.found.iter().find(|a| tail(&a.id) == class || stem(&a.id) == tail(&class)))?;
        Some((found.name.clone(), found.icon.clone()))
    }

    /// Ask the registry again which entries have sidecars: none when it is
    /// not there, as they were when it answers wrong.
    fn refresh_sidecars(&self) {
        if let Some(found) = registry::sidecars() {
            self.take_sidecars(found);
        }
        if let Some(found) = registry::suggestions() {
            self.take_suggestions(&found);
        }
    }

    fn take_suggestions(&self, found: &[registry::Suggestion]) {
        let mut state = self.state.borrow_mut();
        let suggestions: Vec<App> = found.iter().map(|s| for_suggestion(s, &state.found)).collect();
        let shown = |apps: &[App]| apps.iter().map(|a| (a.id.clone(), a.name.clone(), a.comment.clone(), a.keywords.clone())).collect::<Vec<_>>();
        if shown(&suggestions) != shown(&state.suggestions) {
            state.suggestions = suggestions;
            state.rebuild();
        }
    }

    /// Not to be suggested again: tessela keeps the list, for every launcher.
    fn dismiss(&self, app: &App) -> Outcome {
        let id = app.id.trim_start_matches(SUGGESTION);
        let done = std::process::Command::new("tessela").args(["catalog", "dismiss", id]).status();
        match done {
            Ok(s) if s.success() => {
                let mut state = self.state.borrow_mut();
                state.suggestions.retain(|a| a.id != app.id);
                state.rebuild();
                Outcome::toast("não será sugerida de novo")
            }
            Ok(s) => Outcome::toast(format!("tessela catalog dismiss: {s}")),
            Err(e) => Outcome::toast(format!("não deu: {e}")),
        }
    }

    fn take_sidecars(&self, found: Vec<registry::Sidecar>) {
        let mut sidecars = HashMap::new();
        let mut commands = Vec::new();
        for s in found {
            match (s.entry, s.command) {
                (Some(entry), _) => {
                    sidecars.insert(entry, s.app);
                }
                (None, Some(program)) => {
                    let app = for_command(&s.app, &program);
                    sidecars.insert(app.id.clone(), s.app);
                    commands.push(app);
                }
                // Something newer: not for this launcher.
                (None, None) => {}
            }
        }
        let mut state = self.state.borrow_mut();
        state.sidecars = sidecars;
        let ids = |apps: &[App]| apps.iter().map(|a| (a.id.clone(), a.keywords.clone())).collect::<Vec<_>>();
        if ids(&state.commands) != ids(&commands) {
            state.commands = commands;
            state.rebuild();
        }
    }

    fn sidecar(&self, app: &App) -> Option<String> {
        self.state.borrow().sidecars.get(app.id.trim_end_matches(".desktop")).cloned()
    }

    fn app(&self, id: &str) -> Option<App> {
        self.state.borrow().apps.get(id.strip_prefix("apps:")?).cloned()
    }

    /// What starting it runs, as a person would type it.
    fn command(&self, app: &App) -> String {
        match self.sidecar(app) {
            Some(name) => format!("tessela open {name}"),
            None => app.exec.join(" "),
        }
    }

    fn launch(&self, app: &App) -> Outcome {
        match platform::launch(app, &self.terminal()) {
            Ok(()) => Outcome::close(),
            Err(e) => Outcome::toast(format!("não abriu: {e}")),
        }
    }

    /// The terminal command apps with `Terminal=true` run in.
    fn terminal(&self) -> Vec<String> {
        let default: Vec<String> = if cfg!(target_os = "linux") {
            vec!["ghostty".into(), "-e".into()]
        } else {
            Vec::new()
        };
        self.db.get("terminal", default)
    }
}

impl Provider for Apps {
    fn id(&self) -> &'static str {
        "apps"
    }
    fn title(&self) -> &'static str {
        "aplicativos"
    }
    fn mixed(&self) -> usize {
        6
    }
    fn items(&self) -> Option<Rc<Vec<Item>>> {
        Some(self.state.borrow().items.clone())
    }
    fn opened(&self) {
        self.scan();
        self.refresh_sidecars();
    }
    fn activate(&self, id: &str, action: &str) -> Outcome {
        let Some(app) = self.app(id) else {
            return Outcome::toast("o app não existe mais");
        };
        // A shortcut runs this without the launcher having opened.
        self.refresh_sidecars();
        match (action, self.sidecar(&app)) {
            ("dismiss", _) if app.id.starts_with(SUGGESTION) => self.dismiss(&app),
            ("copy", _) => match platform::copy(&self.command(&app)) {
                Ok(()) => Outcome::close_with("comando copiado"),
                Err(e) => Outcome::toast(e.to_string()),
            },
            (_, Some(sidecar)) => match registry::open(&sidecar) {
                Ok(()) => Outcome::close(),
                Err(Some(e)) => Outcome::toast(format!("não abriu: {e}")),
                // Gone since it was asked: the entry, as it says.
                Err(None) => {
                    self.state.borrow_mut().sidecars.clear();
                    self.launch(&app)
                }
            },
            (_, None) => self.launch(&app),
        }
    }
    fn preview(&self, id: &str) -> Preview {
        let Some(app) = self.app(id) else { return Preview::None };
        Preview::Text {
            title: app.name.clone(),
            text: String::new(),
            facts: vec![
                ("comando".into(), self.command(&app)),
                ("id".into(), app.id.clone()),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_with_a_sidecar_shows_how_it_starts() {
        let apps = Apps::new(crate::db::Store::memory());
        let viewer = App { id: "org.example.Viewer.desktop".into(), exec: vec!["viewer".into(), "%f".into()], ..App::default() };
        let other = App { id: "org.example.Other.desktop".into(), exec: vec!["other".into()], ..App::default() };
        apps.state.borrow_mut().sidecars.insert("org.example.Viewer".into(), "viewer".into());
        assert_eq!(apps.sidecar(&viewer).as_deref(), Some("viewer"));
        assert_eq!(apps.command(&viewer), "tessela open viewer");
        assert_eq!(apps.sidecar(&other), None);
        assert_eq!(apps.command(&other), "other");
    }

    #[test]
    fn a_terminal_program_with_a_sidecar_is_listed_while_the_registry_names_it() {
        let apps = Apps::new(crate::db::Store::memory());
        let side = |app: &str, entry: Option<&str>, command: Option<&str>| registry::Sidecar {
            app: app.into(),
            entry: entry.map(Into::into),
            command: command.map(Into::into),
        };
        let before = apps.items().unwrap().len();
        apps.take_sidecars(vec![side("viewer", Some("org.example.Viewer"), None), side("top", None, Some("btop")), side("new", None, None)]);
        let items = apps.items().unwrap();
        assert_eq!(items.len(), before + 1);
        let top = items.iter().find(|i| i.id == "apps:tessela:top").expect("listed");
        assert_eq!((top.title.as_str(), top.keywords.as_str()), ("top", "btop"));
        let app = apps.app("apps:tessela:top").unwrap();
        assert_eq!(apps.sidecar(&app).as_deref(), Some("top"));
        assert_eq!(apps.command(&app), "tessela open top");
        assert_eq!(app.exec, ["tessela", "open", "top"]);
        assert_eq!(apps.state.borrow().sidecars.get("org.example.Viewer").map(String::as_str), Some("viewer"));
        apps.take_sidecars(Vec::new());
        assert_eq!(apps.items().unwrap().len(), before);
        assert!(apps.app("apps:tessela:top").is_none());
    }

    #[test]
    fn a_catalogs_sidecar_is_found_by_the_name_of_the_app_it_is_for() {
        let apps = Apps::new(crate::db::Store::memory());
        let calc = App { id: "org.gnome.Calculator.desktop".into(), name: "Calculadora".into(), ..App::default() };
        apps.state.borrow_mut().found.push(calc);
        apps.state.borrow_mut().rebuild();
        let before = apps.items().unwrap().len();
        let suggestion = |id: &str, key: &str, value: &str, offers: &[&str]| registry::Suggestion {
            id: id.into(),
            title: id.rsplit('.').next().unwrap().into(),
            target: [(key.to_string(), value.to_string())].into(),
            offers: offers.iter().map(|o| o.to_string()).collect(),
        };
        apps.take_suggestions(&[
            suggestion("org.gnome.Calculator", "desktop", "org.gnome.Calculator", &[]),
            suggestion("cli.github.gh", "path", "gh", &["widget: Meus PRs", "intent: Abrir issue"]),
        ]);
        let items = apps.items().unwrap();
        assert_eq!(items.len(), before + 2);
        let calc = items.iter().find(|i| i.id == "apps:catalog:org.gnome.Calculator").expect("listed");
        assert_eq!((calc.title.as_str(), calc.subtitle.as_str()), ("Integração: Calculator", "para Calculadora"));
        assert!(calc.keywords.contains("Calculadora"));
        let gh = apps.app("apps:catalog:cli.github.gh").unwrap();
        assert_eq!(gh.comment, "widget: Meus PRs · intent: Abrir issue");
        assert!(gh.keywords.split(' ').any(|w| w == "gh"));
        // Installing is tessela's, in a terminal, where it shows what it reaches and asks.
        assert_eq!(gh.exec, ["tessela", "catalog", "install", "--wait", "cli.github.gh"]);
        assert!(gh.terminal);
        assert_eq!(apps.sidecar(&gh), None);
        let actions: Vec<_> = items.iter().find(|i| i.id == "apps:catalog:cli.github.gh").unwrap().actions.iter().map(|a| a.id.clone()).collect();
        assert_eq!(actions, ["open", "dismiss"]);
        apps.take_suggestions(&[]);
        assert_eq!(apps.items().unwrap().len(), before);
    }
}

/// Tessela's `registry` provider, beside this service.
mod registry {
    #[cfg(unix)]
    fn client() -> Option<tessela_service::platform::Client> {
        let sock = tessela_service::services_dir().join("registry.sock");
        tessela_service::platform::Client::connect(sock).ok()
    }

    /// What the registry's `sidecars` topic lists: the entry a sidecar is
    /// for, or the program of one that has none.
    #[derive(serde::Deserialize)]
    pub struct Sidecar {
        pub app: String,
        #[serde(default)]
        pub entry: Option<String>,
        #[serde(default)]
        pub command: Option<String>,
    }

    /// A catalog's sidecar for an app here, as the `suggestions` topic says.
    #[derive(serde::Deserialize)]
    pub struct Suggestion {
        pub id: String,
        pub title: String,
        /// One key: `desktop`, `flatpak` or `path`, and what it is.
        #[serde(rename = "match")]
        pub target: std::collections::BTreeMap<String, String>,
        #[serde(default)]
        pub offers: Vec<String>,
    }

    /// Empty when the registry is not there, or is older than suggestions.
    #[cfg(unix)]
    pub fn suggestions() -> Option<Vec<Suggestion>> {
        let Some(mut c) = client() else { return Some(Vec::new()) };
        let Ok(list) = c.get("suggestions") else { return Some(Vec::new()) };
        serde_json::from_value(list).ok()
    }

    #[cfg(not(unix))]
    pub fn suggestions() -> Option<Vec<Suggestion>> {
        Some(Vec::new())
    }

    /// Empty when the registry is not there, nothing when it answers wrong.
    #[cfg(unix)]
    pub fn sidecars() -> Option<Vec<Sidecar>> {
        let Some(mut c) = client() else { return Some(Vec::new()) };
        let list = c.get("sidecars").ok()?;
        serde_json::from_value(list).ok()
    }

    /// Fails with nothing when the registry is not there.
    #[cfg(unix)]
    pub fn open(app: &str) -> Result<(), Option<String>> {
        let mut c = client().ok_or(None)?;
        c.call("open", serde_json::json!({ "app": app })).map(drop).map_err(|e| Some(e.to_string()))
    }

    #[cfg(not(unix))]
    pub fn sidecars() -> Option<Vec<Sidecar>> {
        Some(Vec::new())
    }

    #[cfg(not(unix))]
    pub fn open(_: &str) -> Result<(), Option<String>> {
        Err(None)
    }
}
