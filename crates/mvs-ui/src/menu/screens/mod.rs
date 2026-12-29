//! The screens a level opens and their own widgets.

use crate::bundle::WData;

pub mod lab;
pub mod lab_hotkeys;
pub mod lab_selectors;
pub mod lab_timer;
pub mod loading;
pub mod main_menu;
pub mod move_list;
pub mod pre_match;
pub mod results;
pub mod results_list;
pub mod results_next;
pub mod sandbox;
pub mod spectator_hotkeys;
pub mod stage_select;
pub mod tutorial;
pub mod welcome;

/// Find a named widget in the imported tree of a menu class.
pub(crate) fn find_node<'a>(n: &'a WData, name: &str) -> Option<&'a WData> {
    if n.n == name {
        return Some(n);
    }
    n.c.iter().find_map(|c| find_node(c, name))
}
