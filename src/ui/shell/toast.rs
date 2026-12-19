//! Top status/update banners and floating bottom toast overlay.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::{GearAppView, Snapshot};
use crate::i18n;
use crate::ui::kit::{
    StudioPalette, card_shadow, s_btn, s_icon, s_icon_btn, s_label, tr_pair,
};
use crate::ui::state::StudioDialog;
use crate::updater::UpdateStatus;

impl GearAppView {
    pub(super) fn v2_banner(
        &self,
        snap: &Snapshot,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some((msg, true)) = &snap.status_banner {
            return Some(
                div()
                    .w_full()
                    .px(px(18.0))
                    .py(px(7.0))
                    .bg(p.pale)
                    .border_b_1()
                    .border_color(p.active_edge)
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(s_icon("icons/alert.svg", 15.0, p.deep))
                    .child(
                        s_label(msg.clone(), 12.5, p.deep)
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    )
                    .child(
                        s_icon_btn("v2-err-close", "icons/close.svg", p, 15.0)
                            .size(px(26.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.core
                                    .update(cx, |core, cx| core.dismiss_status_banner(cx));
                            })),
                    )
                    .into_any_element(),
            );
        }
        if let UpdateStatus::Available(release) = &snap.update_status {
            let text = i18n::tr_fmt(
                lang,
                "settings.update_banner_available",
                &[("version", &release.version)],
            );
            return Some(
                div()
                    .w_full()
                    .px(px(18.0))
                    .py(px(6.0))
                    .bg(p.pale)
                    .border_b_1()
                    .border_color(p.active_edge)
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        s_label(text, 12.5, p.deep)
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    )
                    .child(
                        s_btn(
                            "v2-banner-view-update",
                            tr_pair(lang, "Xem cập nhật", "View update"),
                            p,
                        )
                        .h(px(26.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.studio.dialog = StudioDialog::Settings { tab: 2 };
                            cx.notify();
                        })),
                    )
                    .into_any_element(),
            );
        }
        None
    }

    pub(super) fn v2_toast(&self, snap: &Snapshot, p: StudioPalette) -> Option<AnyElement> {
        let toast_text = self
            .studio
            .toast
            .as_ref()
            .map(|(m, _)| m.clone())
            .or_else(|| snap.hotplug_toast.as_ref().map(|(m, _)| m.clone()));
        toast_text.map(|msg| {
            div()
                .absolute()
                .bottom(px(20.0))
                .left(gpui::relative(0.5))
                .ml(px(-140.0))
                .w(px(280.0))
                .px(px(16.0))
                .py(px(10.0))
                .rounded(px(10.0))
                .bg(p.toast)
                .shadow(card_shadow(p))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    s_label(msg, 12.5, p.toast_ink)
                        .font_weight(FontWeight::MEDIUM)
                        .text_center(),
                )
                .into_any_element()
        })
    }
}
