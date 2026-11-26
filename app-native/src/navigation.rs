use pp_ui::{LyricsModel, MainWindow, Shell, WindowChrome};
use slint::{ComponentHandle, private_unstable_api::re_exports::WindowInner};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct History {
    entries: Vec<(String, String)>,
    index: usize,
    mini_lyrics: Option<(bool, bool)>,
}
impl History {
    fn visit(&mut self, page: String, id: String) {
        // Mini is a temporary window mode. Jump or Ctrl+N can leave it
        // directly, so it must not become the destination of Back.
        if page != "Mini"
            && self
                .entries
                .get(self.index)
                .is_some_and(|entry| entry.0 == "Mini")
        {
            self.index = self.index.saturating_sub(1);
            self.entries.truncate(self.index + 1);
        }
        if self
            .entries
            .get(self.index)
            .is_some_and(|entry| entry.0 == page && entry.1 == id)
        {
            return;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push((page, id));
        self.index = self.entries.len() - 1;
    }
    fn apply(&mut self, ui: &MainWindow) {
        let shell = ui.global::<Shell>();
        let (page, id) = &self.entries[self.index];
        let current = shell.get_page();
        let lyrics = ui.global::<LyricsModel>();
        if current != page.as_str() || shell.get_page_id() != id.as_str() {
            WindowInner::from_pub(ui.window()).close_all_popups();
            pp_ui::cancel_pointer(ui);
        }
        if current == "Now Playing" && page != "Now Playing" {
            if page == "Mini" {
                // Keep the reading choice for the return from the temporary window.
                self.mini_lyrics = Some((lyrics.get_open(), lyrics.get_full_list()));
            }
            ui.global::<WindowChrome>().set_jump_open(false);
            lyrics.set_open(false);
            lyrics.set_full_list(false);
            // The narrow drawer is modal. A docked queue can follow the user
            // because it reserves space and has no outside-dismiss surface.
            if !shell.get_queue_docked() {
                shell.invoke_show_queue(false, false);
            }
        }
        shell.set_page_id(id.as_str().into());
        let mini_lyrics = if current == "Mini" && page != "Mini" {
            self.mini_lyrics.take()
        } else {
            None
        };
        if page == "Now Playing" && current != "Now Playing" {
            let (open, full_list) = mini_lyrics.unwrap_or((true, false));
            lyrics.set_open(open);
            lyrics.set_full_list(full_list);
        }
        shell.set_page(page.as_str().into());
        shell.set_can_back(self.index > 0);
        shell.set_can_forward(self.index + 1 < self.entries.len());
    }
}
pub fn install(ui: &MainWindow) {
    let state = Rc::new(RefCell::new(History::default()));
    state.borrow_mut().visit("Home".into(), String::new());
    let history = state.clone();
    let weak = ui.as_weak();
    ui.global::<Shell>().on_navigate(move |page, id| {
        let history = history.clone();
        let weak = weak.clone();
        // A popup action can navigate from inside TouchArea::clicked. Let the
        // release finish before tearing down that popup and its input stack.
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                let mut h = history.borrow_mut();
                h.visit(page.to_string(), id.to_string());
                h.apply(&ui);
            }
        });
    });
    let weak = ui.as_weak();
    ui.global::<Shell>().on_history(move |delta| {
        let state = state.clone();
        let weak = weak.clone();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                let mut h = state.borrow_mut();
                h.index = h
                    .index
                    .saturating_add_signed(delta as isize)
                    .min(h.entries.len() - 1);
                h.apply(&ui);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn branching_after_back_clears_forward_and_preserves_detail_id() {
        let mut history = History::default();
        for id in ["1", "2", "3"] {
            history.visit("Album".into(), id.into());
        }
        history.index = 0;
        history.visit("Album".into(), "1".into());
        assert_eq!(history.entries.len(), 3);
        history.visit("Album".into(), "4".into());
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.entries[history.index].1, "4");
    }

    #[test]
    fn navigating_out_of_mini_does_not_put_it_behind_now_playing() {
        let mut history = History::default();
        for page in ["Home", "Now Playing", "Mini", "Now Playing"] {
            history.visit(page.into(), String::new());
        }
        assert_eq!(history.index, 1);
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.entries[0].0, "Home");
    }
}
