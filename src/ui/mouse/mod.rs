//! Mouse Studio UI modules (stage, 2D art fallback, 3D orbit viewport,
//! and contextual inspectors for DPI, performance, button remapping, and switch testing).

pub mod art;
pub mod buttons;
pub mod dpi;
pub mod performance;
pub mod stage;

use gpui::{Context, Div, FontWeight, SharedString, prelude::*};

use crate::app::GearAppView;
use crate::ui::kit::{StudioPalette, s_help_btn, s_label, section_head};
use crate::ui::state::HelpTopic;

/// Shared mouse inspector section heading delegating to [`section_head`] with
/// optional `?` help-explainer button and right-side readout text.
pub(super) fn mouse_section_head(
    title: impl Into<SharedString>,
    topic: Option<HelpTopic>,
    right_text: Option<String>,
    p: StudioPalette,
    cx: &mut Context<GearAppView>,
) -> Div {
    let help_btn = topic.map(|t| {
        s_help_btn(("v2-help", t as usize), p)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_help_explainer(t, cx);
            }))
            .into_any_element()
    });
    let right = right_text.map(|txt| {
        s_label(txt, 12.5, p.sub)
            .font_weight(FontWeight::SEMIBOLD)
            .into_any_element()
    });
    section_head(title, help_btn, right, p)
}
