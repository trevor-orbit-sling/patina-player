//! Per-profile order and visibility for the native library header.
use crate::{Context, model};
use pp_app::App;
use pp_ui::{MainWindow, TopBar, TopBarItem};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};

const KEY: &str = "native.topBar";

#[derive(Clone, Copy)]
struct Item {
    key: &'static str,
    label: &'static str,
    shown: bool,
}

pub(crate) struct Layout {
    items: Vec<Item>,
    jump_icon: bool,
}

impl Layout {
    pub(crate) fn saved(app: &App) -> Self {
        Self::read(app.settings().get(KEY.into()))
    }

    fn read(value: Option<Value>) -> Self {
        let value = value.unwrap_or_default();
        let mut remaining: Vec<_> = [
            ("history", "Back and forward", true),
            ("jump", "Jump", true),
            ("server", "Server status", false),
            ("player", "Now playing pill", false),
            ("for-you", "For You", false),
            ("settings", "Settings", false),
            ("queue", "Queue", true),
        ]
        .map(|(key, label, shown)| Item { key, label, shown })
        .into();
        let mut items = Vec::new();
        if let Some(saved) = value["items"].as_array() {
            for entry in saved {
                if let Some(index) = remaining.iter().position(|i| entry["key"] == i.key) {
                    let mut item = remaining.remove(index);
                    item.shown = entry["shown"].as_bool().unwrap_or(item.shown);
                    items.push(item);
                }
            }
        }
        items.extend(remaining);
        Self {
            items,
            jump_icon: value["jumpIcon"].as_bool().unwrap_or(false),
        }
    }

    fn edit(&mut self, key: &str, action: &str) {
        if action == "reset" {
            *self = Self::read(None);
            return;
        }
        let Some(index) = self.items.iter().position(|i| i.key == key) else {
            return;
        };
        match action {
            "toggle" => self.items[index].shown = !self.items[index].shown,
            "earlier" if index > 0 => self.items.swap(index, index - 1),
            "later" if index + 1 < self.items.len() => self.items.swap(index, index + 1),
            "icon" | "field" if key == "jump" => self.jump_icon = action == "icon",
            _ => {}
        }
    }

    fn document(&self) -> Value {
        let items: Vec<_> = self
            .items
            .iter()
            .map(|i| json!({"key": i.key, "shown": i.shown}))
            .collect();
        json!({"items": items, "jumpIcon": self.jump_icon})
    }

    pub(crate) fn display(self, ui: &MainWindow) {
        let bar = ui.global::<TopBar>();
        bar.set_jump_icon(self.jump_icon);
        bar.set_jump_shown(self.items.iter().any(|i| i.key == "jump" && i.shown));
        bar.set_visible_items(model(
            self.items
                .iter()
                .filter(|i| i.shown)
                .map(|i| i.key.into())
                .collect(),
        ));
        let items: Vec<_> = self
            .items
            .into_iter()
            .map(|i| TopBarItem {
                key: i.key.into(),
                title: i.label.into(),
                shown: i.shown,
            })
            .collect();
        // Keep the editor's delegates (and their focus) alive across edits.
        let current = bar.get_items();
        if current.row_count() == items.len() {
            for (index, item) in items.into_iter().enumerate() {
                if current.row_data(index).as_ref() != Some(&item) {
                    current.set_row_data(index, item);
                }
            }
        } else {
            bar.set_items(model(items));
        }
    }
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let ctx = ctx.clone();
    ui.global::<TopBar>().on_edit(move |key, action| {
        ctx.submit(move |app, view| async move {
            let mut layout = Layout::saved(&app);
            layout.edit(&key, &action);
            app.settings().set(KEY.into(), layout.document()).await?;
            view.update(move |ui| layout.display(&ui));
            Ok(())
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_preferences_preserve_known_choices_and_restore_missing_controls() {
        let mut layout = Layout::read(Some(json!({
            "jumpIcon": true,
            "items": [{"key": "queue", "shown": false}, {"key": "removed"},
                      {"key": "queue", "shown": true}, {"key": "jump"}]
        })));
        assert_eq!(layout.items.len(), 7);
        assert_eq!(layout.items[0].key, "queue");
        assert!(!layout.items[0].shown);
        assert!(layout.items[1].shown && layout.jump_icon);
        layout.edit("queue", "earlier");
        layout.edit("queue", "later");
        layout.edit("queue", "toggle");
        let reloaded = Layout::read(Some(layout.document()));
        assert_eq!(reloaded.items[1].key, "queue");
        assert!(reloaded.items[1].shown);
        layout.edit("", "reset");
        assert_eq!(layout.document(), Layout::read(None).document());
    }
}
