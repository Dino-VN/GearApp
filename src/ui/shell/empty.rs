//! Empty / scanning / permission-blocked device onboarding canvas with
//! macOS permission CTA, rescan action, and Demo preview launch.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::GearAppView;
use crate::i18n;
use crate::providers::{BlockedDevice, request_hid_permission_macos};
use crate::ui::kit::{
    StudioPalette, s_btn, s_btn_primary, s_icon, s_label, studio_stage_backdrop, tr_pair,
};
use crate::ui::state::TourTarget;

impl GearAppView {
    pub(super) fn v2_empty_or_blocked(
        &self,
        blocked: Option<&BlockedDevice>,
        scanning: bool,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_blocked = blocked.is_some();
        let title = if let Some(b) = blocked {
            i18n::tr_fmt(
                lang,
                "devices.permission_title",
                &[("device", &b.product_name)],
            )
        } else if scanning {
            i18n::tr(lang, "devices.empty_scanning")
        } else {
            tr_pair(lang, "Chưa có thiết bị", "No connected devices").to_string()
        };
        let desc = if let Some(b) = blocked {
            if b.is_permission_error {
                i18n::tr(lang, "devices.permission_macos_hint")
            } else {
                i18n::tr(lang, "devices.permission_hid_blocked")
            }
        } else {
            tr_pair(
                lang,
                "Kết nối chuột hoặc bàn phím qua USB-C hoặc đầu thu không dây.",
                "Connect a mouse or keyboard via USB-C or wireless receiver.",
            )
            .to_string()
        };

        div()
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .bg(p.stage_bg)
            .flex()
            .items_center()
            .justify_center()
            .p(px(28.0))
            .child(studio_stage_backdrop(p))
            .child(
                div()
                    .relative()
                    .max_w(px(460.0))
                    .children(self.studio.marker(TourTarget::Connect))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(16.0))
                    .child(s_icon(
                        if is_blocked {
                            "icons/gear.svg"
                        } else {
                            "icons/usb.svg"
                        },
                        44.0,
                        p.sub,
                    ))
                    .child(
                        s_label(title, 20.0, p.ink)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center(),
                    )
                    .child(s_label(desc, 13.0, p.mut_text).text_center())
                    .child(
                        div()
                            .mt(px(4.0))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_center()
                            .gap(px(8.0))
                            .when(is_blocked, |d| {
                                d.child(
                                    s_btn_primary(
                                        "v2-grant-perm",
                                        tr_pair(lang, "Mở Cài đặt quyền", "Open Permissions"),
                                        p,
                                    )
                                    .on_click(|_, _, _| request_hid_permission_macos()),
                                )
                            })
                            .child(
                                s_btn("v2-empty-rescan", tr_pair(lang, "Quét lại", "Rescan"), p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.rescan(cx);
                                        this.studio_toast("Đang quét thiết bị…", cx);
                                    })),
                            )
                            .child(
                                s_btn(
                                    "v2-empty-demo",
                                    tr_pair(lang, "Xem thử Demo", "Try Demo"),
                                    p,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.enter_demo(cx);
                                        this.studio_toast("Đã kết nối 7 thiết bị Demo", cx);
                                    },
                                )),
                            ),
                    ),
            )
            .into_any_element()
    }
}
