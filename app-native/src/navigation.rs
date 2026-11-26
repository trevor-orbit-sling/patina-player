use pp_ui::{LyricsModel, MainWindow, Shell, WindowChrome};
use slint::{ComponentHandle, private_unstable_api::re_exports::WindowInner};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Default)]
struct History {
    entries: Vec<(String, String)>,
    index: usize,
}
impl History {
    fn visit(&mut self, page: String, id: String) {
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
        let replacing_page = current != page.as_str();
        if replacing_page || shell.get_page_id() != id.as_str() {
            WindowInner::from_pub(ui.window()).close_all_popups();
        }
        if replacing_page {
            pp_ui::cancel_pointer(ui);
        }
        if current == "Now Playing" && page != "Now Playing" {
            ui.global::<WindowChrome>().set_jump_open(false);
            lyrics.set_open(false);
            // The narrow drawer is modal. A docked queue can follow the user
            // because it reserves space and has no outside-dismiss surface.
            if !shell.get_queue_docked() {
                shell.invoke_show_queue(false, false);
            }
        }
        shell.set_page_id(id.as_str().into());
        if page == "Now Playing" && current != "Now Playing" {
            lyrics.set_open(true);
        }
        shell.set_page(page.as_str().into());
        shell.set_can_back(self.index > 0);
        shell.set_can_forward(self.index + 1 < self.entries.len());
    }
}
pub fn install(ui: &MainWindow) {
    let state = Rc::new(RefCell::new(History::default()));
    state.borrow_mut().visit("Home".into(), String::new());
    let serial = Rc::new(Cell::new(0_u64));
    let history = state.clone();
    let weak = ui.as_weak();
    let generation = serial.clone();
    ui.global::<Shell>()
        .on_navigate_cover(move |id, account, art, x, y, size| {
            generation.set(generation.get().wrapping_add(1));
            let token = generation.get();
            let generation = generation.clone();
            let history = history.clone();
            let weak = weak.clone();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ui) = weak.upgrade() {
                    if generation.get() != token
                        || ui.global::<pp_ui::Connection>().get_active_id() != account
                    {
                        return;
                    }
                    let shell = ui.global::<Shell>();
                    shell.set_cover_id(id.clone());
                    shell.set_cover_account(account);
                    shell.set_cover_art(art);
                    shell.set_cover_x(x);
                    shell.set_cover_y(y);
                    shell.set_cover_size(size);
                    let mut h = history.borrow_mut();
                    h.visit("Album".into(), id.to_string());
                    h.apply(&ui);
                }
            });
        });
    let history = state.clone();
    let weak = ui.as_weak();
    let generation = serial.clone();
    ui.global::<Shell>().on_navigate(move |page, id| {
        generation.set(generation.get().wrapping_add(1));
        let token = generation.get();
        let generation = generation.clone();
        let history = history.clone();
        let weak = weak.clone();
        // A popup action can navigate from inside TouchArea::clicked. Let the
        // release finish before tearing down that popup and its input stack.
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                if generation.get() != token {
                    return;
                }
                ui.global::<Shell>().set_cover_id("".into());
                let mut h = history.borrow_mut();
                h.visit(page.to_string(), id.to_string());
                h.apply(&ui);
            }
        });
    });
    let weak = ui.as_weak();
    ui.global::<Shell>().on_history(move |delta| {
        serial.set(serial.get().wrapping_add(1));
        let token = serial.get();
        let generation = serial.clone();
        let state = state.clone();
        let weak = weak.clone();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                if generation.get() != token {
                    return;
                }
                ui.global::<Shell>().set_cover_id("".into());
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
}
