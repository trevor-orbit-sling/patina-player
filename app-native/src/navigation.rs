use pp_ui::{
    Connection, LyricsModel, MainWindow, NowPlayingModel, Playback, PointerInput, Shell,
    WindowChrome,
};
use slint::{ComponentHandle, private_unstable_api::re_exports::WindowInner};
use std::{cell::RefCell, rc::Rc};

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
fn clear_cover(ui: &MainWindow) {
    let shell = ui.global::<Shell>();
    shell.set_cover_id("".into());
    shell.set_cover_account("".into());
    shell.set_cover_art(Default::default());
}
fn clear_player_flight(ui: &MainWindow) {
    let shell = ui.global::<Shell>();
    shell.set_player_flight("".into());
    shell.set_player_flight_art(Default::default());
}
pub fn install(ui: &MainWindow) {
    let weak = ui.as_weak();
    ui.global::<Shell>().on_clear_player_flight(move || {
        if let Some(ui) = weak.upgrade() {
            clear_player_flight(&ui);
        }
    });
    let weak = ui.as_weak();
    ui.global::<Shell>().on_clear_cover(move |id, account| {
        if let Some(ui) = weak.upgrade() {
            let shell = ui.global::<Shell>();
            if shell.get_cover_id() == id && shell.get_cover_account() == account {
                clear_cover(&ui);
            }
        }
    });
    let state = Rc::new(RefCell::new(History::default()));
    state.borrow_mut().visit("Home".into(), String::new());
    let history = state.clone();
    let weak = ui.as_weak();
    ui.global::<Shell>()
        .on_navigate_cover(move |id, account, art, x, y, size| {
            let history = history.clone();
            let weak = weak.clone();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ui) = weak.upgrade() {
                    if ui.global::<pp_ui::Connection>().get_active_id() != account {
                        return;
                    }
                    clear_player_flight(&ui);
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
    ui.global::<Shell>()
        .on_navigate_player(move |id, account, art, x, y, width, height| {
            let history = history.clone();
            let weak = weak.clone();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ui) = weak.upgrade() {
                    let valid = ui.global::<Connection>().get_active_id() == account
                        && ui.global::<Playback>().get_queue_id() == id;
                    clear_cover(&ui);
                    clear_player_flight(&ui);
                    let shell = ui.global::<Shell>();
                    if valid {
                        shell.set_player_flight_id(id);
                        shell.set_player_flight_account(account);
                        shell.set_player_flight_art(art);
                        shell.set_player_source_x(x);
                        shell.set_player_source_y(y);
                        shell.set_player_source_width(width);
                        shell.set_player_source_height(height);
                        shell.set_player_flight("open".into());
                    }
                    let mut h = history.borrow_mut();
                    h.visit("Now Playing".into(), String::new());
                    h.apply(&ui);
                }
            });
        });
    let history = state.clone();
    let weak = ui.as_weak();
    ui.global::<Shell>().on_navigate(move |page, id| {
        let history = history.clone();
        let weak = weak.clone();
        // A popup action can navigate from inside TouchArea::clicked. Let the
        // release finish before tearing down that popup and its input stack.
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                clear_cover(&ui);
                clear_player_flight(&ui);
                let mut h = history.borrow_mut();
                h.visit(page.to_string(), id.to_string());
                h.apply(&ui);
            }
        });
    });
    let weak = ui.as_weak();
    ui.global::<Shell>().on_history(move |delta| {
        // Snapshot the visible pose and input modality before deferring, pointer
        // cancellation, or the lyrics and queue changes in History::apply.
        let snapshot = weak.upgrade().and_then(|ui| {
            let shell = ui.global::<Shell>();
            let h = state.try_borrow().ok()?;
            let target = h
                .index
                .saturating_add_signed(delta as isize)
                .min(h.entries.len() - 1);
            let playback = ui.global::<Playback>();
            let pose = shell.get_player_pose();
            if delta < 0
                && target != h.index
                && shell.get_page() == "Now Playing"
                && h.entries[target].0 != "Now Playing"
                && !ui.global::<PointerInput>().get_keyboard()
                && !playback.get_queue_id().is_empty()
                && pose.width > 0.0
                && pose.height > 0.0
            {
                let account = ui.global::<Connection>().get_active_id();
                let id = playback.get_queue_id();
                let art = if shell.get_player_flight() == "open"
                    && shell.get_player_flight_id() == id
                    && shell.get_player_flight_account() == account
                {
                    shell.get_player_flight_art()
                } else {
                    let cover = ui.global::<NowPlayingModel>().get_cover();
                    if cover.size().width > 0 {
                        cover
                    } else {
                        playback.get_cover()
                    }
                };
                Some((
                    id,
                    account,
                    art,
                    pose,
                    h.index,
                    h.entries[h.index].clone(),
                    target,
                    h.entries[target].clone(),
                ))
            } else {
                None
            }
        });
        let state = state.clone();
        let weak = weak.clone();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                clear_cover(&ui);
                let shell = ui.global::<Shell>();
                clear_player_flight(&ui);
                let mut h = state.borrow_mut();
                let target = h
                    .index
                    .saturating_add_signed(delta as isize)
                    .min(h.entries.len() - 1);
                if let Some((id, account, art, pose, from_index, from, to_index, to)) = snapshot {
                    if h.index == from_index
                        && target == to_index
                        && h.entries[h.index] == from
                        && h.entries[target] == to
                        && shell.get_page() == from.0.as_str()
                        && shell.get_page_id() == from.1.as_str()
                        && from.0 == "Now Playing"
                        && to.0 != "Now Playing"
                        && ui.global::<Connection>().get_active_id() == account
                        && ui.global::<Playback>().get_queue_id() == id
                    {
                        shell.set_player_flight_id(id);
                        shell.set_player_flight_account(account);
                        shell.set_player_flight_art(art);
                        shell.set_player_source_x(pose.x);
                        shell.set_player_source_y(pose.y);
                        shell.set_player_source_width(pose.width);
                        shell.set_player_source_height(pose.height);
                        shell.set_player_flight("return".into());
                    }
                }
                h.index = target;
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
