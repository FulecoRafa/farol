//! Installed applications: desktop entries, `.app` bundles, Start menu.
//!
//! An entry with a Tessela sidecar (tessela's docs/adr/0035) starts through
//! the `registry` provider, as `tessela open <sidecar>` does: in its
//! sidecar's scope, with what the sidecar adds. The provider runs beside this
//! service, for the launcher surface's `provider:registry`; where it does not
//! answer, the entry starts as it says.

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
    items: Rc<Vec<Item>>,
    apps: HashMap<String, App>,
    /// Entry id (without `.desktop`) → the sidecar that starts it.
    sidecars: HashMap<String, String>,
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
        let apps = platform::apps();
        let items = apps
            .iter()
            .map(|a| Item {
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
            })
            .collect();
        let mut state = self.state.borrow_mut();
        state.stamp = Some(stamp);
        state.items = Rc::new(items);
        state.apps = apps.into_iter().map(|a| (a.id.clone(), a)).collect();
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
            .apps
            .values()
            .find(|a| a.wm_class.to_lowercase() == class)
            .or_else(|| state.apps.values().find(|a| stem(&a.id) == class))
            .or_else(|| state.apps.values().find(|a| tail(&a.id) == class || stem(&a.id) == tail(&class)))?;
        Some((found.name.clone(), found.icon.clone()))
    }

    /// Ask the registry again which entries have sidecars: none when it is
    /// not there, as they were when it answers wrong.
    fn refresh_sidecars(&self) {
        if let Some(found) = registry::sidecars() {
            self.state.borrow_mut().sidecars = found;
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
}

/// Tessela's `registry` provider, beside this service.
mod registry {
    use std::collections::HashMap;

    #[cfg(unix)]
    fn client() -> Option<tessela_service::platform::Client> {
        let sock = tessela_service::services_dir().join("registry.sock");
        tessela_service::platform::Client::connect(sock).ok()
    }

    /// Entry id → sidecar: empty when the registry is not there, nothing
    /// when it answers wrong.
    #[cfg(unix)]
    pub fn sidecars() -> Option<HashMap<String, String>> {
        #[derive(serde::Deserialize)]
        struct Sidecar {
            app: String,
            entry: String,
        }
        let Some(mut c) = client() else { return Some(HashMap::new()) };
        let list = c.get("sidecars").ok()?;
        let list: Vec<Sidecar> = serde_json::from_value(list).ok()?;
        Some(list.into_iter().map(|s| (s.entry, s.app)).collect())
    }

    /// Fails with nothing when the registry is not there.
    #[cfg(unix)]
    pub fn open(app: &str) -> Result<(), Option<String>> {
        let mut c = client().ok_or(None)?;
        c.call("open", serde_json::json!({ "app": app })).map(drop).map_err(|e| Some(e.to_string()))
    }

    #[cfg(not(unix))]
    pub fn sidecars() -> Option<HashMap<String, String>> {
        Some(HashMap::new())
    }

    #[cfg(not(unix))]
    pub fn open(_: &str) -> Result<(), Option<String>> {
        Err(None)
    }
}
