use std::cell::Cell;
use std::rc::Rc;

use adw::glib;
use adw::gtk;
use adw::prelude::*;

pub(crate) const DEFAULT_WHEEL_SCROLL_ROWS: u32 = 3;
pub(crate) const MIN_WHEEL_SCROLL_ROWS: u32 = 1;
pub(crate) const MAX_WHEEL_SCROLL_ROWS: u32 = 10;

pub(crate) fn clamp_wheel_scroll_rows(rows: u32) -> u32 {
    rows.clamp(MIN_WHEEL_SCROLL_ROWS, MAX_WHEEL_SCROLL_ROWS)
}

pub(crate) fn parse_wheel_scroll_rows(value: Option<&str>) -> u32 {
    value
        .and_then(|value| value.parse::<u32>().ok())
        .map(clamp_wheel_scroll_rows)
        .unwrap_or(DEFAULT_WHEEL_SCROLL_ROWS)
}

fn wheel_scroll_distance(delta_y: f64, rows: u32, row_height_px: f64) -> f64 {
    delta_y * clamp_wheel_scroll_rows(rows) as f64 * row_height_px
}

/// Apply a configurable row-based step to physical mouse-wheel detents.
/// Smooth surface scrolling (touchpads and high-resolution gestures) stays native.
pub(crate) fn install_wheel_scroll_controller(
    scrolled: &gtk::ScrolledWindow,
    rows_per_step: Rc<Cell<u32>>,
    row_height_px: f64,
) {
    let adjustment = scrolled.vadjustment();
    let controller = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    controller.connect_scroll(move |controller, _delta_x, delta_y| {
        if controller.unit() != gtk::gdk::ScrollUnit::Wheel || delta_y == 0.0 {
            return glib::Propagation::Proceed;
        }

        let distance = wheel_scroll_distance(delta_y, rows_per_step.get(), row_height_px);
        let lower = adjustment.lower();
        let upper = (adjustment.upper() - adjustment.page_size()).max(lower);
        adjustment.set_value((adjustment.value() + distance).clamp(lower, upper));
        glib::Propagation::Stop
    });
    scrolled.add_controller(controller);
}

#[cfg(test)]
mod tests {
    use super::{
        clamp_wheel_scroll_rows, parse_wheel_scroll_rows, wheel_scroll_distance,
        DEFAULT_WHEEL_SCROLL_ROWS,
    };

    #[test]
    fn missing_or_invalid_setting_uses_three_rows_by_default() {
        assert_eq!(parse_wheel_scroll_rows(None), DEFAULT_WHEEL_SCROLL_ROWS);
        assert_eq!(parse_wheel_scroll_rows(Some("invalid")), 3);
    }

    #[test]
    fn configured_scroll_rows_are_clamped_to_supported_range() {
        assert_eq!(clamp_wheel_scroll_rows(0), 1);
        assert_eq!(clamp_wheel_scroll_rows(1), 1);
        assert_eq!(clamp_wheel_scroll_rows(7), 7);
        assert_eq!(clamp_wheel_scroll_rows(11), 10);
        assert_eq!(parse_wheel_scroll_rows(Some("0")), 1);
        assert_eq!(parse_wheel_scroll_rows(Some("12")), 10);
    }

    #[test]
    fn wheel_detents_move_exactly_the_configured_number_of_rows() {
        assert_eq!(wheel_scroll_distance(1.0, 3, 34.0), 102.0);
        assert_eq!(wheel_scroll_distance(-1.0, 3, 34.0), -102.0);
        assert_eq!(wheel_scroll_distance(2.0, 2, 34.0), 136.0);
    }
}
