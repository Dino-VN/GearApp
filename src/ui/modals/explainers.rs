//! Per-topic `?` Explainer modals covering all 17 topics, including dynamic
//! DKS / Mod-Tap / Toggle behavior cards backed by the active key selection.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::GearAppView;
use crate::device::DeviceState;
use crate::device::layout::cap_for_slot;
use crate::ui::keyboard::{dks_plot_canvas, layout as kui};
use crate::ui::kit::{
    StudioPalette, StudioStyle, fmt_num, key_badge, s_btn_primary, s_label, tr_pair,
};
use crate::ui::state::HelpTopic;

use super::explainer_figures::explainer_figure_canvas;

impl GearAppView {
    pub(super) fn v2_explainer_modal(
        &self,
        topic: HelpTopic,
        dev: Option<&DeviceState>,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Dynamic behavior explainers (DKS / Mod-Tap / Toggle) reflect the currently selected key!
        if matches!(
            topic,
            HelpTopic::Dks | HelpTopic::ModTap | HelpTopic::Toggle
        ) {
            return self.v2_behavior_explainer_modal(topic, dev, p, wide, lang, cx);
        }

        let cur_hz = dev
            .map(|d| {
                d.keyboard
                    .as_ref()
                    .map(|k| k.polling_rate_hz)
                    .unwrap_or(d.settings.polling_rate_hz)
            })
            .unwrap_or(1000)
            .max(125);
        let cycle_ms = 1000.0 / cur_hz as f32;

        let (title, desc, tip): (String, String, String) = match topic {
            HelpTopic::Act => (
                tr_pair(lang, "Khi nào máy nhận phím?", "When does a key register?").into(),
                tr_pair(
                    lang,
                    "Điểm nhận là độ sâu mà máy bắt đầu tính một lần nhấn. Vạch cam càng gần đầu hành trình, bạn càng ít phải nhấn sâu.",
                    "Actuation is the depth where a press registers. A line closer to the top takes less travel.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Thử 2.0 mm khi gõ văn bản. Nếu muốn chạm nhẹ đã nhận, thử 0.5 mm rồi bấm Nhấn thử.",
                    "Try 2.0 mm for typing. For a lighter touch, try 0.5 mm and click Simulate.",
                )
                .into(),
            ),
            HelpTopic::Rt => (
                "Rapid Trigger".into(),
                tr_pair(
                    lang,
                    "Sau lần nhận đầu tiên, cảm biến đo quãng đường bạn vừa nhấc lên hoặc nhấn xuống. Bạn không cần đưa phím về vị trí ban đầu giữa hai lần nhấn.",
                    "After the first press, the switch tracks relative lift and press distance so you can repeat without returning to the top.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Ví dụ với ngưỡng 0.2 mm: nhấn đến 3.0 mm rồi nhấc lên 2.8 mm để nhả, nhấn xuống lại 3.0 mm để nhận ngay.",
                    "At 0.2 mm: press to 3.0 mm, lift to 2.8 mm to release, then press down 0.2 mm to reactivate.",
                )
                .into(),
            ),
            HelpTopic::Socd => (
                "SOCD / Snap Tap".into(),
                tr_pair(
                    lang,
                    "Khi hai phím đối hướng cùng được giữ, chỉ phím nhấn sau có hiệu lực. Ví dụ đang đi trái bằng A rồi nhấn D, nhân vật lập tức chuyển sang phải.",
                    "When two opposing directions are held together, the most recent press wins immediately.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Chỉ bật nếu trò chơi hoặc giải đấu bạn tham gia cho phép ưu tiên hướng cuối.",
                    "Only enable this when permitted by your game or tournament rules.",
                )
                .into(),
            ),
            HelpTopic::Dead => (
                tr_pair(lang, "Vùng chết", "Dead zones").into(),
                tr_pair(
                    lang,
                    "Đoạn hành trình sát đáy hoặc sát đỉnh mà cảm biến bỏ qua. Tăng nhẹ nếu phím tự nhấp nháy khi bạn vẫn đang giữ yên.",
                    "Small ranges near the bottom or top ignored by the sensor to prevent flicker while holding steady.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Vùng chết quá lớn làm ngắn hành trình hữu ích. Nên bắt đầu từ giá trị nhỏ (0.1 mm).",
                    "Large dead zones shorten usable travel. Start with a small value like 0.1 mm.",
                )
                .into(),
            ),
            HelpTopic::Preset => (
                tr_pair(lang, "Cấu hình nhanh và chế độ từ", "Presets & magnetic modes").into(),
                tr_pair(
                    lang,
                    "Cả hai đều đặt lại điểm nhận và Rapid Trigger trên toàn bàn phím. Khi bạn chỉnh riêng từng phím, bàn phím tự chuyển sang Tùy chỉnh.",
                    "Both apply actuation and Rapid Trigger globally. Editing individual keys switches to Custom.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Êm ái (2.0 mm) phù hợp gõ chữ; Nhạy (0.5 mm) phản hồi sớm; Gaming bật thêm Rapid Trigger.",
                    "Soft (2.0 mm) suits typing; Sensitive (0.5 mm) triggers early; Gaming adds Rapid Trigger.",
                )
                .into(),
            ),
            HelpTopic::Layer => (
                tr_pair(lang, "Hai lớp phím", "Two key layers").into(),
                tr_pair(
                    lang,
                    "Lớp chính dùng khi bấm bình thường. Lớp Fn chỉ kích hoạt khi bạn giữ phím Fn, mỗi lớp lưu cách gán độc lập.",
                    "The main layer is active normally. Hold Fn to access separate assignments on the Fn layer.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Ví dụ: giữ nguyên F1 ở lớp chính và gán Tắt âm cho F1 ở lớp Fn.",
                    "Example: keep F1 on the main layer and bind Mute to Fn + F1.",
                )
                .into(),
            ),
            HelpTopic::Dpi => (
                tr_pair(lang, "DPI thay đổi điều gì?", "What does DPI change?").into(),
                tr_pair(
                    lang,
                    "Cùng một quãng rê chuột, DPI cao hơn gửi nhiều tín hiệu di chuyển hơn nên con trỏ đi xa hơn.",
                    "Higher DPI sends more movement counts for the same physical travel, moving the pointer farther.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Chọn một mức để kích hoạt ngay. Nút DPI trên chuột sẽ xoay vòng qua các mức đã bật.",
                    "Select any stage to activate it now. The mouse DPI button cycles through active stages.",
                )
                .into(),
            ),
            HelpTopic::Hz => (
                tr_pair(lang, "Tần số quét", "Polling rate").into(),
                tr_pair(
                    lang,
                    "Số lần thiết bị gửi dữ liệu trạng thái về máy tính mỗi giây. Tần số càng cao, độ trễ giữa hai gói càng nhỏ.",
                    "How many times per second the device reports to your computer. Higher rates lower input intervals.",
                )
                .into(),
                if lang.eq_ignore_ascii_case("en") {
                    format!(
                        "At {} Hz each report cycle takes {:.3} ms. Higher rates consume more battery.",
                        fmt_num(cur_hz),
                        cycle_ms
                    )
                } else {
                    format!(
                        "Ở {} Hz, mỗi chu kỳ dài {:.3} ms. Tần số 4K–8K giúp mượt hơn nhưng tốn pin hơn.",
                        fmt_num(cur_hz),
                        cycle_ms
                    )
                },
            ),
            HelpTopic::Lod => (
                tr_pair(lang, "Nhấc chuột khỏi bàn (LOD)", "Lift-off distance (LOD)").into(),
                tr_pair(
                    lang,
                    "LOD là độ cao mà cảm biến ngừng theo dõi khi bạn nhấc chuột. LOD thấp hạn chế lệch tâm ngắm khi nhấc đặt lại chuột.",
                    "LOD is the height where tracking cuts off when lifting. Lower LOD reduces cursor drift when repositioning.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Nếu cảm biến bị mất dấu trên lót chuột của bạn, hãy tăng LOD lên từng nấc nhỏ.",
                    "If tracking skips on your mousepad, raise LOD one step at a time.",
                )
                .into(),
            ),
            HelpTopic::Debounce => (
                tr_pair(lang, "Lọc tín hiệu nhấp (Debounce)", "Debounce filter").into(),
                tr_pair(
                    lang,
                    "Công tắc chuột có thể nảy tiếp điểm khi bấm một lần. Độ trễ lọc giúp bỏ qua các xung nhiễu thừa trong vài mili giây.",
                    "Switches can bounce briefly on click. Debounce filters stray duplicate signals within a few milliseconds.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Nếu một lần bấm bị nhận thành hai (double-click), hãy tăng nhẹ Debounce rồi thử lại ở mục Kiểm tra.",
                    "If single clicks register twice, raise debounce slightly and retest in the Tester tab.",
                )
                .into(),
            ),
            HelpTopic::Motion => (
                "Motion Sync".into(),
                tr_pair(
                    lang,
                    "Chuột đọc cảm biến nhiều lần giữa hai lần gửi dữ liệu. Motion Sync căn thời điểm lấy mẫu trùng nhịp gửi USB để chuyển động đều đặn hơn.",
                    "Motion Sync aligns sensor sampling with USB polling intervals for smoother, more consistent motion timing.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Mỗi chấm tròn là một mẫu cảm biến; các vạch đứng là lúc chuột gửi báo cáo về máy.",
                    "Each dot represents a sensor sample; vertical lines mark USB report intervals.",
                )
                .into(),
            ),
            HelpTopic::Ripple => (
                tr_pair(lang, "Lọc rung (Ripple Control)", "Ripple Control").into(),
                tr_pair(
                    lang,
                    "Làm mượt các dao động siêu nhỏ trên đường rê ở DPI rất cao trong khi vẫn giữ nguyên đường cong của tay bạn.",
                    "Smooths micro-jitter at very high DPI while preserving the overall curve of your hand motion.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Bật nếu con trỏ hơi rung ở DPI cao; tắt nếu bạn muốn tín hiệu thô tuyệt đối khi ngắm bắn.",
                    "Try enabling at high DPI if tracking jitters; turn off for raw unfiltered aim.",
                )
                .into(),
            ),
            HelpTopic::Snap => (
                tr_pair(lang, "Gióng thẳng (Angle Snapping)", "Angle Snapping").into(),
                tr_pair(
                    lang,
                    "Khi bạn rê gần ngang hoặc gần dọc, cảm biến tự kéo nhẹ đường đi về trục thẳng hơn.",
                    "When moving nearly horizontally or vertically, the sensor nudges tracking toward a straight axis.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Hữu ích khi vẽ đường thẳng trong thiết kế. Nên tắt khi chơi game FPS để giữ trọn điều chỉnh nhỏ.",
                    "Helpful for drawing straight lines; keep off in FPS games to preserve micro-adjustments.",
                )
                .into(),
            ),
            HelpTopic::Range => (
                tr_pair(lang, "Chế độ tầm xa (Ultra Long Range)", "Ultra Long Range").into(),
                tr_pair(
                    lang,
                    "Tăng công suất thu phát không dây khi chuột đặt xa đầu thu 2.4 GHz hoặc có nhiều vật cản.",
                    "Boosts wireless radio stability when the mouse is farther from the 2.4 GHz receiver.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Ưu tiên đặt đầu thu gần chuột hơn bằng cáp nối dài; bật chế độ này nếu vẫn cần khoảng cách xa.",
                    "Placing the receiver closer is best; turn this on when you must sit farther away.",
                )
                .into(),
            ),
            _ => (String::new(), String::new(), String::new()),
        };

        self.help_card(
            title,
            explainer_figure_canvas(topic, dev, p, lang),
            desc,
            tip,
            StudioStyle { p, wide, lang },
            cx,
        )
    }

    fn v2_behavior_explainer_modal(
        &self,
        topic: HelpTopic,
        dev: Option<&DeviceState>,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let kb = dev.and_then(|d| d.keyboard.as_ref());
        let single_slot = if self.kb_selection.len() == 1 {
            Some(self.kb_selection[0])
        } else {
            None
        };
        let key_name = match (kb, single_slot) {
            (Some(k), Some(s)) => cap_for_slot(k, s)
                .map(|c| c.legend.to_string())
                .unwrap_or_else(|| "K".into()),
            _ => "K".into(),
        };
        let type_name = match topic {
            HelpTopic::Dks => "DKS",
            HelpTopic::ModTap => "Mod-Tap",
            _ => "Toggle",
        };
        let title = if single_slot.is_some() {
            if lang.eq_ignore_ascii_case("en") {
                format!("{} · Key {}", type_name, key_name)
            } else {
                format!("{} · Phím {}", type_name, key_name)
            }
        } else if lang.eq_ignore_ascii_case("en") {
            format!("{} · Example with K", type_name)
        } else {
            format!("{} · Ví dụ với phím K", type_name)
        };

        let (visual, desc, tip): (AnyElement, String, String) = match topic {
            HelpTopic::Dks => {
                let (deep_um10, actions, has_any) = if let (Some(k), Some(s)) = (kb, single_slot) {
                    let cfg = k.keys.get(s as usize).copied().unwrap_or_default();
                    let sub =
                        |i: usize| k.sub_keymaps[i].get(s as usize).copied().unwrap_or([0; 4]);
                    let arr = [sub(0), sub(1), sub(2), sub(3)];
                    let any = cfg.mode == 2 && arr.iter().any(|a| *a != [0; 4]);
                    let deep = if cfg.mode == 2 {
                        cfg.dks_travel_um10
                    } else {
                        300
                    };
                    (deep, arr, any)
                } else {
                    (300, [[0; 4]; 4], false)
                };
                let deep_txt = format!("{:.1} mm", deep_um10 as f32 / 100.0);
                let stages = [
                    tr_pair(lang, "Nhấn nông", "Light press"),
                    tr_pair(lang, "Nhấn sâu", "Deep press"),
                    tr_pair(lang, "Nhả sâu", "Deep release"),
                    tr_pair(lang, "Nhả nông", "Light release"),
                ];
                let unused = tr_pair(lang, "Bỏ qua", "Skipped");
                let display_vals: [String; 4] = if has_any {
                    [0, 1, 2, 3].map(|i| {
                        if actions[i] == [0; 4] {
                            unused.into()
                        } else {
                            kui::keymap_entry_label(actions[i], unused)
                        }
                    })
                } else {
                    [
                        key_name.clone(),
                        "Shift".into(),
                        unused.into(),
                        unused.into(),
                    ]
                };

                let vis =
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .when(!has_any, |d| {
                            d.child(
                                s_label(tr_pair(lang, "Ví dụ minh họa", "Example"), 11.0, p.deep)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                        })
                        .child(dks_plot_canvas(
                            deep_um10 as f32 / 100.0,
                            deep_txt.clone(),
                            lang,
                            p,
                        ))
                        .child(div().w_full().grid().grid_cols(2).gap(px(6.0)).children(
                            (0..4).map(|i| {
                                div()
                                    .p(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.edge)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(s_label(
                                        format!("{}. {}", i + 1, stages[i]),
                                        11.5,
                                        p.sub,
                                    ))
                                    .child(
                                        s_label(display_vals[i].clone(), 11.5, p.ink)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                            }),
                        ))
                        .into_any_element();

                let d_txt = if lang.eq_ignore_ascii_case("en") {
                    format!(
                        "Press {} through points 1 and 2, then release through 3 and 4. Only assigned points emit a command.",
                        key_name
                    )
                } else {
                    format!(
                        "Nhấn {} xuống để đi qua mốc 1 rồi 2. Thả tay để đi ngược qua mốc 3 rồi 4. Mỗi mốc chỉ gửi lệnh nếu bạn đã gán phím.",
                        key_name
                    )
                };
                let t_txt = if lang.eq_ignore_ascii_case("en") && has_any {
                    format!(
                        "Release before {deep_txt} to skip the two deep actions at points 2 and 3."
                    )
                } else if lang.eq_ignore_ascii_case("en") {
                    format!(
                        "This example sends {key_name} on a shallow press and Shift at {deep_txt}. No actions are assigned yet."
                    )
                } else if has_any {
                    format!(
                        "Nếu nhả trước khi chạm {}, bạn sẽ bỏ qua cả hai mốc sâu 2 và 3.",
                        deep_txt
                    )
                } else {
                    format!(
                        "Ví dụ trên gửi {} khi nhấn nông và Shift khi nhấn sâu đến {}. Bạn chưa gán lệnh nào.",
                        key_name, deep_txt
                    )
                };
                (vis, d_txt, t_txt)
            }
            HelpTopic::ModTap => {
                let (tap_s, hold_s, ms) = if let (Some(k), Some(s)) = (kb, single_slot) {
                    let cfg = k.keys.get(s as usize).copied().unwrap_or_default();
                    if cfg.mode == 3 {
                        let hold = k.sub_keymaps[0]
                            .get(s as usize)
                            .copied()
                            .unwrap_or([0, 0, 225, 0]);
                        let tap = k.sub_keymaps[1]
                            .get(s as usize)
                            .copied()
                            .unwrap_or([0, 0, 4, 0]);
                        (
                            kui::keymap_entry_label(tap, "A"),
                            kui::keymap_entry_label(hold, "Shift"),
                            cfg.mt_time_ms.clamp(50, 1000),
                        )
                    } else {
                        (key_name.clone(), "Shift".into(), 180)
                    }
                } else {
                    ("A".into(), "Shift".into(), 180)
                };

                let vis = div()
                    .w_full()
                    .p(px(14.0))
                    .rounded(px(11.0))
                    .bg(p.inset)
                    .border_1()
                    .border_color(p.edge)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(s_label(
                                tr_pair(lang, "Ngưỡng thời gian", "Hold threshold"),
                                11.5,
                                p.sub,
                            ))
                            .child(
                                s_label(format!("{} ms", ms), 12.0, p.deep)
                                    .font_weight(FontWeight::BOLD),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                s_label(tr_pair(lang, "Bấm nhanh", "Tap"), 12.0, p.ink).w(px(74.0)),
                            )
                            .child(div().w(px(78.0)).h(px(10.0)).rounded_full().bg(p.accent))
                            .child(div().flex_1())
                            .child(key_badge(tap_s.clone(), true, p)),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                s_label(tr_pair(lang, "Giữ lâu", "Hold"), 12.0, p.ink).w(px(74.0)),
                            )
                            .child(div().w(px(164.0)).h(px(10.0)).rounded_full().bg(p.primary))
                            .child(div().flex_1())
                            .child(key_badge(hold_s.clone(), false, p)),
                    )
                    .into_any_element();

                let d_txt = format!(
                    "Thời gian bạn giữ {} quyết định máy nhận phím nào. Quá ngưỡng {} ms sẽ chuyển từ bấm nhanh sang giữ lâu.",
                    key_name, ms
                );
                let t_txt = format!(
                    "Thả trước {} ms để gửi {}. Giữ từ {} ms trở lên để gửi {}.",
                    ms, tap_s, ms, hold_s
                );
                if lang.eq_ignore_ascii_case("en") {
                    (
                        vis,
                        format!("How long you hold {key_name} determines which key is sent."),
                        format!(
                            "Release before {ms} ms to send {tap_s}. Hold for {ms} ms or longer to send {hold_s}."
                        ),
                    )
                } else {
                    (vis, d_txt, t_txt)
                }
            }
            _ => {
                let hold_mode = kb
                    .and_then(|k| single_slot.and_then(|s| k.keys.get(s as usize)))
                    .is_none_or(|c| c.mode != 5);
                let seq = if hold_mode {
                    [
                        (
                            tr_pair(lang, "Bấm lần 1", "First press"),
                            tr_pair(lang, "Đang giữ", "Held"),
                            true,
                        ),
                        (
                            tr_pair(lang, "Thả tay", "Lift"),
                            tr_pair(lang, "Vẫn giữ", "Still held"),
                            true,
                        ),
                        (
                            tr_pair(lang, "Bấm lần 2", "Second press"),
                            tr_pair(lang, "Đã nhả", "Released"),
                            false,
                        ),
                    ]
                } else {
                    [
                        (
                            tr_pair(lang, "Bấm lần 1", "First press"),
                            tr_pair(lang, "Nhấn lặp", "Repeating"),
                            true,
                        ),
                        (
                            tr_pair(lang, "Thả tay", "Lift"),
                            tr_pair(lang, "Vẫn lặp", "Still firing"),
                            true,
                        ),
                        (
                            tr_pair(lang, "Bấm lần 2", "Second press"),
                            tr_pair(lang, "Đã dừng", "Stopped"),
                            false,
                        ),
                    ]
                };

                let vis = div()
                    .w_full()
                    .p(px(12.0))
                    .rounded(px(11.0))
                    .bg(p.inset)
                    .border_1()
                    .border_color(p.edge)
                    .grid()
                    .grid_cols(3)
                    .gap(px(8.0))
                    .children(seq.into_iter().map(|(step_l, state_l, on)| {
                        div()
                            .p(px(10.0))
                            .rounded(px(9.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(if on { p.accent.alpha(0.5) } else { p.edge })
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.0))
                            .child(s_label(step_l, 11.0, p.sub))
                            .child(key_badge(key_name.clone(), on, p))
                            .child(
                                s_label(state_l, 11.5, if on { p.deep } else { p.mut_text })
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                    }))
                    .into_any_element();

                let d_txt = if lang.eq_ignore_ascii_case("en") && hold_mode {
                    format!(
                        "Tap {key_name} once to keep it held down continuously after lifting your finger. Tap again to release it."
                    )
                } else if lang.eq_ignore_ascii_case("en") {
                    format!(
                        "Tap {key_name} once for continuous automatic rapid-fire presses. Tap again to stop."
                    )
                } else if hold_mode {
                    format!(
                        "Bấm {} một lần rồi thả tay: bàn phím vẫn giữ tín hiệu {} liên tục như khi bạn đè phím. Bấm lần nữa để nhả.",
                        key_name, key_name
                    )
                } else {
                    format!(
                        "Bấm {} một lần để bàn phím tự động nhấn lặp {} liên tục. Bấm lần nữa để dừng.",
                        key_name, key_name
                    )
                };
                let t_txt = if hold_mode {
                    tr_pair(
                        lang,
                        "Nếu muốn tự động nhấn lặp liên tục thay vì giữ chặt, hãy chọn Nhấn lặp.",
                        "Choose Auto-repeat if you want repeated rapid-fire presses instead of a continuous hold.",
                    )
                    .into()
                } else {
                    tr_pair(
                        lang,
                        "Nếu muốn giữ chặt phím liên tục (ví dụ chạy/ngồi), hãy chọn Giữ liên tục.",
                        "Choose Toggle hold if you want the key held continuously (e.g., sprint or crouch).",
                    )
                    .into()
                };
                (vis, d_txt, t_txt)
            }
        };

        self.help_card(title, visual, desc, tip, StudioStyle { p, wide, lang }, cx)
    }

    fn help_card(
        &self,
        title: String,
        visual: AnyElement,
        desc: String,
        tip: String,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        self.modal_shell(
            if wide { 512.0 } else { 446.0 },
            div()
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(self.modal_head(title, p, cx))
                .child(visual)
                .child(
                    s_label(desc, if wide { 15. } else { 13.5 }, p.sub).line_height(px(if wide {
                        23.
                    } else {
                        21.
                    })),
                )
                .child(
                    div()
                        .w_full()
                        .pt(px(12.))
                        .border_t_1()
                        .border_color(p.edge)
                        .child(
                            s_label(tip, if wide { 14. } else { 12.5 }, p.mut_text)
                                .line_height(px(if wide { 21. } else { 19. })),
                        ),
                )
                .child(
                    div().w_full().flex().justify_end().mt(px(3.)).child(
                        s_btn_primary("v2-help-ok", tr_pair(lang, "Đã hiểu", "Got it"), p)
                            .on_click(cx.listener(|this, _, _, cx| this.close_studio_dialog(cx))),
                    ),
                )
                .into_any_element(),
            p,
            cx,
        )
    }
}
