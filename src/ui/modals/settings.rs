//! Full in-app Settings view (`Chung | Thông báo | Cập nhật`) with miniature Light/Dark theme cards.

use std::time::Instant;

use gpui::{AnyElement, Context, Div, FontWeight, Rgba, Stateful, div, prelude::*, px, rgb};

use crate::app::{GearAppView, Snapshot, open_locales_folder};
use crate::i18n;
use crate::ui::kit::{
    RefreshIcon, Reveal, StudioPalette, glide, icon_button, pref_group, pref_row, reveal, s_btn,
    s_btn_primary, s_icon, s_icon_btn, s_label, s_scrollbar, s_seg_item, s_seg_track, s_toggle,
    tr_pair,
};
use crate::ui::state::StudioDialog;
use crate::updater::{CURRENT_VERSION, UpdateStatus};

/// Miniature visual Light/Dark workspace thumbnail.
fn theme_preview_card(
    id: &'static str,
    dark_card: bool,
    selected: bool,
    label_txt: &'static str,
    wide: bool,
    p: StudioPalette,
) -> Stateful<Div> {
    let paper = if dark_card {
        rgb(0x1c2826)
    } else {
        rgb(0xfcfdfc)
    };
    let stage = if dark_card {
        rgb(0x364b45)
    } else {
        rgb(0xe5edea)
    };
    let ink = if dark_card {
        rgb(0xb6cac2)
    } else {
        rgb(0x59716a)
    };
    let accent = if dark_card {
        rgb(0xff9278)
    } else {
        rgb(0xd74c2e)
    };
    let w = if wide { 140.0 } else { 112.0 };
    let h = if wide { 72.0 } else { 58.0 };

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .p(px(2.0))
                .rounded(px(9.0))
                .relative()
                .border_2()
                .border_color(Rgba::default())
                .child(glide(
                    "theme-border",
                    f32::from(selected),
                    760.,
                    div()
                        .absolute()
                        .inset(px(-2.))
                        .rounded(px(9.))
                        .border_2()
                        .border_color(p.accent),
                    |d, t| d.opacity(t.clamp(0., 1.)),
                ))
                .child(
                    div()
                        .w(px(w))
                        .h(px(h))
                        .rounded(px(7.0))
                        .bg(paper)
                        .border_1()
                        .border_color(p.ctrl_edge)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .h(px(11.0))
                                .w_full()
                                .border_b_1()
                                .border_color(ink.alpha(0.24))
                                .px(px(5.0))
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(accent))
                                .child(
                                    div()
                                        .w(px(18.0))
                                        .h(px(2.5))
                                        .rounded_full()
                                        .bg(ink.alpha(0.7)),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .w_full()
                                .flex()
                                .child(
                                    div()
                                        .w(px(14.0))
                                        .h_full()
                                        .bg(paper)
                                        .border_r_1()
                                        .border_color(ink.alpha(0.2))
                                        .py(px(5.0))
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            div().w(px(6.0)).h(px(6.0)).rounded(px(2.0)).bg(accent),
                                        )
                                        .child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded(px(2.0))
                                                .bg(ink.alpha(0.42)),
                                        )
                                        .child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded(px(2.0))
                                                .bg(ink.alpha(0.42)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .h_full()
                                        .bg(stage)
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.0))
                                        .child(
                                            div()
                                                .w(px(13.0))
                                                .h(px(20.0))
                                                .rounded(px(6.5))
                                                .bg(accent),
                                        )
                                        .child(
                                            div()
                                                .w(px(36.0))
                                                .h(px(5.0))
                                                .rounded_full()
                                                .bg(paper)
                                                .p(px(1.0))
                                                .child(
                                                    div()
                                                        .w(px(10.0))
                                                        .h_full()
                                                        .rounded_full()
                                                        .bg(accent),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(30.0))
                                        .h_full()
                                        .bg(paper)
                                        .border_l_1()
                                        .border_color(ink.alpha(0.2))
                                        .p(px(4.5))
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.5))
                                        .child(
                                            div()
                                                .w(px(15.0))
                                                .h(px(2.5))
                                                .rounded_full()
                                                .bg(ink.alpha(0.65)),
                                        )
                                        .child(
                                            div().w(px(19.0)).h(px(2.0)).rounded_full().bg(accent),
                                        )
                                        .child(
                                            div()
                                                .w(px(12.0))
                                                .h(px(2.0))
                                                .rounded_full()
                                                .bg(ink.alpha(0.4)),
                                        ),
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .size(px(15.0))
                        .rounded_full()
                        .bg(if selected { p.primary } else { Rgba::default() })
                        .border_1()
                        .border_color(if selected { p.primary } else { p.tick })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(selected, |d| {
                            d.child(s_icon("icons/check.svg", 10.0, p.primary_ink))
                        }),
                )
                .child(
                    s_label(label_txt, 12.0, if selected { p.deep } else { p.sub }).font_weight(
                        if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        },
                    ),
                ),
        )
}

impl GearAppView {
    pub(crate) fn v2_settings_page(
        &self,
        snap: &Snapshot,
        tab: usize,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &snap.settings;
        let has_update = matches!(snap.update_status, UpdateStatus::Available(_));
        let nav_items: [(&str, &str); 3] = [
            ("icons/sliders.svg", tr_pair(lang, "Chung", "General")),
            (
                "icons/bell.svg",
                tr_pair(lang, "Thông báo", "Notifications"),
            ),
            ("icons/download.svg", tr_pair(lang, "Cập nhật", "Updates")),
        ];

        let nav = div()
            .w(px(if wide { 310.0 } else { 226.0 }))
            .flex_none()
            .h_full()
            .bg(p.rail_bg)
            .border_r_1()
            .border_color(p.edge)
            .px(px(if wide { 22.0 } else { 14.0 }))
            .pt(px(if wide { 40.0 } else { 26.0 }))
            .pb(px(if wide { 26.0 } else { 18.0 }))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(if wide { 7.0 } else { 5.0 }))
                    .child(
                        div().px(px(12.0)).pb(px(14.0)).child(
                            s_label(
                                tr_pair(lang, "Cài đặt", "Settings"),
                                if wide { 22.0 } else { 19.0 },
                                p.ink,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        ),
                    )
                    .children(nav_items.into_iter().enumerate().map(|(i, (ico, lbl))| {
                        let active = tab == i;
                        let col = if active { p.deep } else { p.sub };
                        div()
                            .id(("v2-set-nav", i))
                            .w_full()
                            .h(px(if wide { 48.0 } else { 42.0 }))
                            .px(px(12.0))
                            .rounded(px(9.0))
                            .cursor_pointer()
                            .bg(if active { p.pale } else { Rgba::default() })
                            .when(!active, move |d| d.hover(move |s| s.bg(p.hover)))
                            .flex()
                            .items_center()
                            .gap(px(11.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.studio.dialog = StudioDialog::Settings { tab: i };
                                cx.notify();
                            }))
                            .child(s_icon(ico, 18.0, col))
                            .child(
                                s_label(lbl, if wide { 15.0 } else { 13.5 }, col).font_weight(
                                    if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    },
                                ),
                            )
                            .when(i == 2 && has_update, |d| {
                                d.child(
                                    div()
                                        .ml_auto()
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(p.accent),
                                )
                            })
                    })),
            )
            .child(
                div()
                    .pt(px(14.0))
                    .px(px(12.0))
                    .border_t_1()
                    .border_color(p.edge)
                    .child(s_label(
                        format!(
                            "GearApp v{}{}",
                            CURRENT_VERSION,
                            if snap.demo_mode { " · Demo" } else { "" }
                        ),
                        12.0,
                        p.mut_text,
                    )),
            );

        let content_body: Vec<AnyElement> = match tab {
            0 => {
                // Chung (Appearance + Language + 3D + Startup)
                let locales = i18n::available_locales();
                let lang_items: Vec<_> = locales
                    .into_iter()
                    .enumerate()
                    .map(|(i, meta)| {
                        let code = meta.code.clone();
                        let active = s.language.eq_ignore_ascii_case(&code);
                        s_seg_item(("v2-set-lang", i), meta.name, active, p).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let c = code.clone();
                                this.core.update(cx, |core, cx| core.set_language(c, cx));
                            },
                        ))
                    })
                    .collect();
                let lang_seg = div()
                    .w(px(184.0))
                    .child(s_seg_track(p, lang_items))
                    .into_any_element();

                let theme_gallery = div()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        theme_preview_card(
                            "v2-set-theme-light",
                            false,
                            !s.dark_mode,
                            tr_pair(lang, "Sáng", "Light"),
                            wide,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.dark_mode = false;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .child(
                        theme_preview_card(
                            "v2-set-theme-dark",
                            true,
                            s.dark_mode,
                            tr_pair(lang, "Tối", "Dark"),
                            wide,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.dark_mode = true;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .into_any_element();

                vec![
                    pref_group(
                        tr_pair(lang, "Giao diện", "Appearance"),
                        vec![
                            pref_row(
                                tr_pair(lang, "Chủ đề", "Theme"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "GearApp ghi nhớ lựa chọn giao diện của bạn.",
                                        "GearApp remembers your theme choice.",
                                    )
                                    .into(),
                                ),
                                theme_gallery,
                                false,
                                false,
                                false,
                                p,
                            ),
                            pref_row(
                                tr_pair(lang, "Ngôn ngữ", "Language"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "Mở thư mục để thêm tệp dịch JSON tùy chỉnh.",
                                        "Open the folder to load custom JSON translations.",
                                    )
                                    .into(),
                                ),
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(lang_seg)
                                    .child(
                                        s_icon_btn("v2-set-loc-dir", "icons/folder.svg", p, 15.0)
                                            .on_click(|_, _, _| open_locales_folder()),
                                    )
                                    .child(
                                        icon_button("v2-set-loc-rel", p)
                                            .child(RefreshIcon {
                                                started: self.studio.locale_refresh,
                                                size: 15.,
                                                color: p.sub,
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.studio.locale_refresh = Some(Instant::now());
                                                i18n::reload();
                                                this.studio_toast("Đã tải lại ngôn ngữ", cx);
                                            })),
                                    )
                                    .into_any_element(),
                                false,
                                false,
                                true,
                                p,
                            ),
                            pref_row(
                                tr_pair(lang, "Hiển thị mô hình chuột 3D", "Show 3D mouse model"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "Tắt để dùng hình ảnh 2D tiết kiệm tài nguyên hơn.",
                                        "Turn off to use the lightweight 2D image.",
                                    )
                                    .into(),
                                ),
                                s_toggle("v2-set-3d", s.show_3d_models, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core
                                            .update(cx, |core, cx| core.toggle_show_3d_models(cx));
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                true,
                                p,
                            ),
                        ],
                        false,
                        p,
                    ),
                    pref_group(
                        tr_pair(lang, "Khởi động và chạy nền", "Startup & background"),
                        vec![
                            pref_row(
                                tr_pair(lang, "Khởi chạy cùng hệ thống", "Launch at login"),
                                None,
                                s_toggle("v2-set-login", s.launch_at_login, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core
                                            .update(cx, |core, cx| core.toggle_launch_at_login(cx));
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                false,
                                p,
                            ),
                            pref_row(
                                tr_pair(lang, "Khởi động ẩn", "Start hidden"),
                                Some(
                                    if s.launch_at_login {
                                        tr_pair(
                                            lang,
                                            "Mở GearApp trong khay hệ thống mà không hiện cửa sổ.",
                                            "Launch quietly into the system tray.",
                                        )
                                    } else {
                                        tr_pair(
                                            lang,
                                            "Bật khởi chạy cùng hệ thống để sử dụng.",
                                            "Enable launch at login to use this option.",
                                        )
                                    }
                                    .into(),
                                ),
                                s_toggle(
                                    "v2-set-hidden",
                                    s.start_minimized && s.launch_at_login,
                                    s.launch_at_login,
                                    p,
                                )
                                .when(s.launch_at_login, |d| {
                                    d.on_click(cx.listener(|this, _, _, cx| {
                                        this.core
                                            .update(cx, |core, cx| core.toggle_start_minimized(cx));
                                    }))
                                })
                                .into_any_element(),
                                true,
                                !s.launch_at_login,
                                true,
                                p,
                            ),
                            pref_row(
                                tr_pair(lang, "Chạy nền khi đóng cửa sổ", "Keep running in tray"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "GearApp vẫn theo dõi pin và DPI trong khay hệ thống.",
                                        "GearApp continues monitoring battery and DPI in the tray.",
                                    )
                                    .into(),
                                ),
                                s_toggle("v2-set-tray", s.run_in_background, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core.update(cx, |core, cx| {
                                            core.toggle_run_in_background(cx)
                                        });
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                true,
                                p,
                            ),
                        ],
                        true,
                        p,
                    ),
                ]
            }
            1 => {
                // Thông báo (including custom low_battery_threshold selector 20/15/10/5/1%)
                let thresholds: [u8; 5] = [20, 15, 10, 5, 1];
                let thresh_items: Vec<_> = thresholds
                    .into_iter()
                    .map(|pct| {
                        s_seg_item(
                            ("v2-set-thresh", pct as usize),
                            format!("{}%", pct),
                            s.low_battery_threshold == pct,
                            p,
                        )
                        .when(s.low_battery_alert, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.low_battery_threshold = pct;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }))
                        })
                    })
                    .collect();
                let thresh_seg = div()
                    .w(px(230.0))
                    .child(s_seg_track(p, thresh_items))
                    .into_any_element();

                vec![
                    pref_group(
                        tr_pair(lang, "Pin và sạc", "Battery & charging"),
                        vec![
                            pref_row(
                                tr_pair(lang, "Cảnh báo pin yếu", "Low battery alert"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "Nhận thông báo khi pin giảm đến ngưỡng đã chọn.",
                                        "Get notified when battery reaches your chosen level.",
                                    )
                                    .into(),
                                ),
                                s_toggle("v2-set-lowbat", s.low_battery_alert, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core.update(cx, |core, cx| {
                                            core.settings.low_battery_alert =
                                                !core.settings.low_battery_alert;
                                            core.save_settings();
                                            cx.notify();
                                        });
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                false,
                                p,
                            ),
                            pref_row(
                                tr_pair(lang, "Ngưỡng pin", "Battery threshold"),
                                None,
                                thresh_seg,
                                true,
                                !s.low_battery_alert,
                                true,
                                p,
                            ),
                            pref_row(
                                tr_pair(lang, "Trạng thái sạc", "Charging status"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "Thông báo khi cắm sạc, đầy pin hoặc rút sạc.",
                                        "Notify when charging starts, completes, or disconnects.",
                                    )
                                    .into(),
                                ),
                                s_toggle("v2-set-chg", s.charging_alert, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core.update(cx, |core, cx| {
                                            core.settings.charging_alert =
                                                !core.settings.charging_alert;
                                            core.save_settings();
                                            cx.notify();
                                        });
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                true,
                                p,
                            ),
                        ],
                        false,
                        p,
                    ),
                    pref_group(
                        tr_pair(lang, "Chuột", "Mouse"),
                        vec![pref_row(
                            tr_pair(lang, "Thay đổi DPI", "DPI changes"),
                            Some(
                                tr_pair(
                                    lang,
                                    "Hiện mức nhạy mới khi bạn bấm nút DPI trên chuột.",
                                    "Show the active sensitivity when pressing the mouse DPI button.",
                                )
                                .into(),
                            ),
                            s_toggle("v2-set-dpi-noti", s.dpi_change_alert, true, p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.settings.dpi_change_alert =
                                            !core.settings.dpi_change_alert;
                                        core.save_settings();
                                        cx.notify();
                                    });
                                }))
                                .into_any_element(),
                            false,
                            false,
                            false,
                            p,
                        )],
                        true,
                        p,
                    ),
                    pref_group(
                        tr_pair(lang, "Xem thử", "Preview"),
                        vec![pref_row(
                            tr_pair(lang, "Thông báo mẫu", "Sample notification"),
                            Some(
                                tr_pair(
                                    lang,
                                    "Gửi thử một thông báo hệ thống ngay bây giờ.",
                                    "Send a test OS notification right now.",
                                )
                                .into(),
                            ),
                            s_btn("v2-set-test-noti", tr_pair(lang, "Gửi thử", "Send test"), p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.send_test_dpi_notification(cx);
                                    });
                                    this.studio_toast("Đã gửi thông báo mẫu", cx);
                                }))
                                .into_any_element(),
                            false,
                            false,
                            false,
                            p,
                        )],
                        true,
                        p,
                    ),
                ]
            }
            _ => {
                // Cập nhật
                let (st_text, st_col) = match &snap.update_status {
                    UpdateStatus::Idle => (
                        tr_pair(lang, "Chưa kiểm tra phiên bản mới", "Not checked yet").to_string(),
                        p.sub,
                    ),
                    UpdateStatus::Checking => (
                        tr_pair(lang, "Đang kiểm tra…", "Checking…").to_string(),
                        p.ink,
                    ),
                    UpdateStatus::UpToDate { .. } => (
                        tr_pair(
                            lang,
                            "Bạn đang dùng phiên bản mới nhất.",
                            "You’re up to date.",
                        )
                        .to_string(),
                        p.charge,
                    ),
                    UpdateStatus::Available(r) => {
                        let text = if r.asset_download_url.is_some() {
                            if lang.eq_ignore_ascii_case("en") {
                                format!("Update v{} is available", r.version)
                            } else {
                                format!("Có bản cập nhật v{}", r.version)
                            }
                        } else if lang.eq_ignore_ascii_case("en") {
                            format!(
                                "Update v{} is available, but no package for this OS yet",
                                r.version
                            )
                        } else {
                            format!(
                                "Có bản cập nhật v{}, nhưng chưa có gói cho hệ điều hành này",
                                r.version
                            )
                        };
                        (text, p.deep)
                    }
                    UpdateStatus::Downloading { version } => {
                        (format!("Đang tải v{}…", version), p.deep)
                    }
                    UpdateStatus::InstalledRestarting { version } => {
                        (format!("Đang khởi động lại lên v{}…", version), p.charge)
                    }
                    UpdateStatus::Error(err) => (err.clone(), p.danger),
                };
                let avail = match &snap.update_status {
                    UpdateStatus::Available(r) => Some(r.clone()),
                    _ => None,
                };
                let action_btn: AnyElement = if let Some(rel) = avail.clone()
                    && rel.asset_download_url.is_some()
                {
                    let ver = rel.version.clone();
                    s_btn_primary(
                        "v2-upd-install",
                        if lang.eq_ignore_ascii_case("en") {
                            format!("Install v{}", ver)
                        } else {
                            format!("Cài đặt v{}", ver)
                        },
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let r = rel.clone();
                        this.core.update(cx, |core, cx| {
                            core.trigger_update_install(r, false, cx);
                        });
                    }))
                    .into_any_element()
                } else if avail.is_some() {
                    s_label(
                        tr_pair(
                            lang,
                            "Chưa có gói cho hệ điều hành này",
                            "No package for this OS yet",
                        ),
                        12.0,
                        p.mut_text,
                    )
                    .into_any_element()
                } else {
                    s_btn(
                        "v2-upd-check",
                        tr_pair(lang, "Kiểm tra ngay", "Check now"),
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.core.update(cx, |core, cx| {
                            core.trigger_update_check(true, cx);
                        });
                    }))
                    .into_any_element()
                };

                let version_card = div()
                    .w_full()
                    .p(px(20.0))
                    .rounded(px(13.0))
                    .bg(p.soft)
                    .flex()
                    .items_center()
                    .gap(px(18.0))
                    .child(s_icon("icons/logo.svg", 46.0, p.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                s_label(format!("GearApp v{}", CURRENT_VERSION), 19.0, p.ink)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(s_label(st_text, 13.0, st_col)),
                    )
                    .child(action_btn)
                    .into_any_element();

                let intervals: [u32; 3] = [1, 6, 24];
                let int_items: Vec<_> = intervals
                    .into_iter()
                    .map(|h| {
                        let lbl = if lang.eq_ignore_ascii_case("en") {
                            format!("{} h", h)
                        } else {
                            format!("{} giờ", h)
                        };
                        s_seg_item(
                            ("v2-upd-int", h as usize),
                            lbl,
                            s.update_check_interval_hours == h,
                            p,
                        )
                        .when(s.auto_check_updates, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.update_check_interval_hours = h;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }))
                        })
                    })
                    .collect();
                let int_seg = div()
                    .w(px(192.0))
                    .child(s_seg_track(p, int_items))
                    .into_any_element();

                let mut out = vec![version_card];
                if let Some(rel) = avail
                    && !rel.notes.trim().is_empty()
                {
                    out.push(
                        div()
                            .w_full()
                            .p(px(12.0))
                            .rounded(px(10.0))
                            .bg(p.inset)
                            .border_1()
                            .border_color(p.edge)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                s_label(
                                    tr_pair(lang, "Ghi chú phát hành", "Release notes"),
                                    12.0,
                                    p.ink,
                                )
                                .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(s_label(rel.notes, 11.5, p.sub))
                            .into_any_element(),
                    );
                }
                out.push(pref_group(
                    tr_pair(lang, "Cập nhật tự động", "Automatic updates"),
                    vec![
                        pref_row(
                            tr_pair(
                                lang,
                                "Tự động kiểm tra cập nhật",
                                "Check for updates automatically",
                            ),
                            Some(
                                tr_pair(
                                    lang,
                                    "Kiểm tra định kỳ khi GearApp đang chạy.",
                                    "Periodically check while GearApp is running.",
                                )
                                .into(),
                            ),
                            s_toggle("v2-upd-auto", s.auto_check_updates, true, p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.settings.auto_check_updates =
                                            !core.settings.auto_check_updates;
                                        core.last_update_check = Instant::now();
                                        core.save_settings();
                                        cx.notify();
                                    });
                                }))
                                .into_any_element(),
                            false,
                            false,
                            false,
                            p,
                        ),
                        pref_row(
                            tr_pair(lang, "Chu kỳ kiểm tra", "Check interval"),
                            None,
                            int_seg,
                            true,
                            !s.auto_check_updates,
                            true,
                            p,
                        ),
                        pref_row(
                            tr_pair(lang, "Tự tải và cài đặt", "Auto-download and install"),
                            Some(
                                if s.auto_check_updates {
                                    tr_pair(
                                        lang,
                                        "Cài đặt phiên bản mới ngay khi tìm thấy.",
                                        "Install new versions automatically when found.",
                                    )
                                } else {
                                    tr_pair(
                                        lang,
                                        "Bật kiểm tra tự động để sử dụng.",
                                        "Enable automatic checks to use this option.",
                                    )
                                }
                                .into(),
                            ),
                            s_toggle(
                                "v2-upd-autoinst",
                                s.auto_install_updates && s.auto_check_updates,
                                s.auto_check_updates,
                                p,
                            )
                            .when(s.auto_check_updates, |d| {
                                d.on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.settings.auto_install_updates =
                                            !core.settings.auto_install_updates;
                                        core.save_settings();
                                        cx.notify();
                                    });
                                }))
                            })
                            .into_any_element(),
                            true,
                            !s.auto_check_updates,
                            true,
                            p,
                        ),
                    ],
                    false,
                    p,
                ));
                out
            }
        };

        let right_pane = div()
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .bg(p.paper)
            .child(
                div()
                    .id("v2-set-scroll")
                    .track_scroll(&self.studio.dialog_scroll)
                    .size_full()
                    .overflow_y_scroll()
                    .px(px(if wide { 70.0 } else { 42.0 }))
                    .py(px(if wide { 44.0 } else { 26.0 }))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(if wide { 1020.0 } else { 770.0 }))
                            .flex()
                            .flex_col()
                            .child(
                                s_label(
                                    nav_items[tab.min(2)].1,
                                    if wide { 32.0 } else { 25.0 },
                                    p.ink,
                                )
                                .font_weight(FontWeight::BOLD)
                                .pb(px(if wide {
                                    28.0
                                } else {
                                    20.0
                                })),
                            )
                            .children(content_body),
                    ),
            )
            .child(s_scrollbar(self.studio.dialog_scroll.clone(), p));

        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .bg(p.paper)
            .flex()
            .items_stretch()
            .child(nav)
            .child(reveal(
                ("settings-tab", tab),
                Reveal::new(0, 200).offset(8., 0.),
                right_pane,
            ))
            .into_any_element()
    }
}
