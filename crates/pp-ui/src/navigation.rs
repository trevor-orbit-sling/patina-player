#![forbid(unsafe_code)]
use crate::MenuNavigation;
use slint::Model;

/// Install once per top-level window. Arrow and initial-letter traversal wrap
/// around the menu and skip actions the caller has disabled.
pub fn install_menu_navigation(global: &MenuNavigation<'_>) {
    global.on_next(|actions, current, direction, prefix| {
        let count = actions.row_count() as i32;
        let prefix = prefix.to_lowercase();
        let start = if current < 0 && direction < 0 {
            0
        } else {
            current
        };
        (1..=count)
            .map(|offset| (start + offset * direction.signum()).rem_euclid(count))
            .find(|&index| {
                actions.row_data(index as usize).is_some_and(|action| {
                    !action.disabled && action.title.to_lowercase().starts_with(&prefix)
                })
            })
            .unwrap_or(current)
    });
}
