//! Contextual spotlight walkthrough tour (`Hướng dẫn`) and layout geometry tests.

use gpui::{
    AnyElement, Bounds, Context, FontWeight, MouseButton, Pixels, Point, Rgba, Size, canvas, div,
    point, prelude::*, px, rgb, size,
};

use crate::app::{GearAppView, Snapshot};
use crate::ui::kit::{
    Reveal, StudioPalette, card_shadow, reveal, s_btn, s_btn_primary, s_label, tr_pair,
};
use crate::ui::state::{StudioDialog, StudioTool, TourTarget};

impl GearAppView {
    pub(crate) fn tour_step(
        &self,
        snap: &Snapshot,
        step: usize,
        lang: &str,
    ) -> (TourTarget, &'static str, &'static str, usize, usize) {
        use TourTarget::*;
        let tr = |vi: &'static str, en: &'static str| tr_pair(lang, vi, en);
        let Some(dev) = snap.selected.as_ref() else {
            return (
                Connect,
                tr("Kết nối thiết bị", "Connect your device"),
                tr(
                    "Cắm chuột hoặc bàn phím rồi bấm Quét lại. Bạn cũng có thể chọn Xem thử Demo để khám phá bảy thiết bị mẫu.",
                    "Connect a mouse or keyboard and rescan, or try Demo to explore seven sample devices.",
                ),
                0,
                1,
            );
        };
        let devices = (
            Devices,
            tr("Chọn thiết bị", "Choose a device"),
            tr(
                "Chọn chuột hoặc bàn phím bên trái. Trong Demo, bạn có thể thử các thiết lập mà không ghi vào thiết bị thật.",
                "Choose a mouse or keyboard on the left. Demo lets you try settings without writing to hardware.",
            ),
        );
        let tools = (
            Tools,
            tr("Chọn việc cần làm", "Pick a tool"),
            tr(
                "Dùng thanh dưới cùng để đổi công cụ. Bảng bên phải sẽ hiện các tùy chọn phù hợp với thiết bị.",
                "Choose a tool below to change the controls on the right.",
            ),
        );
        let inspector = (
            Inspector,
            tr("Chỉnh ngay tại đây", "Edit in place"),
            if dev
                .keyboard
                .as_ref()
                .is_some_and(|k| !k.supports_profiles())
            {
                tr(
                    "Các tùy chọn của công cụ nằm ở đây. Bấm Thông tin để xem phiên bản phần cứng.",
                    "Adjust this tool here. Open Details for hardware information.",
                )
            } else {
                tr(
                    "Đổi hồ sơ ở trên để lưu các thiết lập khác nhau. Bấm dấu hỏi cạnh tên tính năng để xem ví dụ.",
                    "Switch profiles at the top to keep different setups. Open the question marks for examples.",
                )
            },
        );
        let steps = match self.studio.tool {
            StudioTool::Key => [
                (
                    Preview,
                    tr("Chọn phím cần chỉnh", "Choose keys"),
                    tr(
                        "Bấm một phím hoặc giữ Shift để chọn nhiều phím. Các phím màu cam sẽ cùng nhận thay đổi.",
                        "Select one key or Shift-click several. Orange keys share your edits.",
                    ),
                ),
                (
                    Actuation,
                    tr("Chọn độ sâu cần nhấn", "Set the trigger depth"),
                    tr(
                        "Sau khi chọn phím, kéo thanh sang trái để phím nhận sớm hơn. Thử 2 mm khi gõ văn bản hoặc 0,5 mm khi chơi game.",
                        "After selecting keys, drag left for a lighter touch. Try 2 mm for typing or 0.5 mm for games.",
                    ),
                ),
                (
                    Lab,
                    tr("Xem lúc máy nhận phím", "See when it registers"),
                    tr(
                        "Quan sát mũi tên đi qua vạch cam. Sau khi kết thúc hướng dẫn, bạn có thể kéo nắp phím xuống để thử mà không đổi cài đặt.",
                        "Watch the arrow cross the orange line. After the tour, drag the keycap to test without changing settings.",
                    ),
                ),
                (
                    RapidTrigger,
                    tr("Nhả nhanh để nhấn lại", "Release and repeat"),
                    tr(
                        "Rapid Trigger cho phép nhấn lại sau khi nhấc nhẹ. Bấm dấu hỏi cạnh tên để xem ví dụ.",
                        "Rapid Trigger lets you press again after a small lift. Open the question mark for an example.",
                    ),
                ),
            ],
            StudioTool::Extra => [
                (
                    Preview,
                    tr("Chọn đúng một phím", "Pick one key"),
                    tr(
                        "Chọn một phím trên sơ đồ. Mỗi thiết lập nâng cao chỉ áp dụng cho phím đó.",
                        "Choose one key on the board. Only that key will change.",
                    ),
                ),
                (
                    Inspector,
                    tr("Chọn cách hoạt động", "Choose a behavior"),
                    tr(
                        "DKS dựa vào độ sâu, Mod-Tap dựa vào thời gian giữ, Toggle dựa vào từng lần bấm. Bấm dấu hỏi để xem ví dụ.",
                        "DKS uses depth, Mod-Tap uses hold time and Toggle uses successive presses. Open a question mark for examples.",
                    ),
                ),
                (
                    SavedKeys,
                    tr("Tìm lại phím đã chỉnh", "Find configured keys"),
                    tr(
                        "Chọn một phím đã thiết lập bên dưới sơ đồ để xem lại hoặc xóa cấu hình nâng cao.",
                        "Use the shortcuts below the board to revisit configured keys.",
                    ),
                ),
                tools,
            ],
            _ => {
                let body = if !dev.is_keyboard() {
                    if snap.settings.show_3d_models && snap.mouse_models.contains_key(&dev.id) {
                        tr(
                            "Kéo để xoay, nhấp đúp để về góc ban đầu. Chọn một nút trên thân chuột để đổi chức năng.",
                            "Drag to rotate and double-click to reset. Select a mouse button to change its assignment.",
                        )
                    } else {
                        tr(
                            "Bạn đang xem ảnh 2D. Mở Gán nút bên dưới để đổi chức năng từng nút chuột.",
                            "In 2D mode, use Buttons below to change assignments.",
                        )
                    }
                } else if self.studio.tool == StudioTool::Light {
                    tr(
                        "Xem trước hiệu ứng trên bàn phím. Dùng bảng bên phải để đổi hiệu ứng và độ sáng.",
                        "Preview the lighting on the keyboard. Use the panel on the right to adjust the effect and brightness.",
                    )
                } else if self.studio.tool == StudioTool::Perf {
                    tr(
                        "Kiểm tra bố cục bàn phím ở đây. Các tùy chọn hiệu suất áp dụng cho cả bàn phím.",
                        "Check the layout here. Performance settings apply to the entire keyboard.",
                    )
                } else {
                    tr(
                        "Chọn phím trên sơ đồ rồi gán chức năng ở bảng bên phải.",
                        "Select a key on the board and assign its action in the right panel.",
                    )
                };
                let controls = if self.studio.tool == StudioTool::Dpi {
                    (
                        Dpi,
                        tr("Chỉnh độ nhạy", "Adjust sensitivity"),
                        tr(
                            "DPI càng cao, con trỏ đi càng xa với cùng một lần rê chuột. Kéo thanh hoặc nhập số để chỉnh mức đang dùng.",
                            "Higher DPI moves the pointer farther for the same motion. Drag the slider or enter a value.",
                        ),
                    )
                } else {
                    inspector
                };
                [
                    devices,
                    (Preview, tr("Thử trên mô hình", "Try the preview"), body),
                    controls,
                    tools,
                ]
            }
        };
        let cur = step.min(steps.len() - 1);
        let (target, title, body) = steps[cur];
        (target, title, body, cur, steps.len())
    }

    pub(super) fn v2_walkthrough_modal(
        &self,
        snap: &Snapshot,
        step: usize,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (target, title, body, cur, total) = self.tour_step(snap, step, lang);
        let last = cur + 1 == total;
        let mut card =
            reveal(
                ("tour-enter", cur),
                Reveal::new(0, 220).offset(0., 8.),
                div()
                    .id("tour-card")
                    .w(px(if wide { 384.0 } else { 308.0 }))
                    .p(px(if wide { 23.0 } else { 18.0 }))
                    .bg(p.paper)
                    .rounded(px(17.0))
                    .shadow(card_shadow(p))
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                s_label(
                                    format!(
                                        "{} {} / {}",
                                        tr_pair(lang, "Bước", "Step"),
                                        cur + 1,
                                        total
                                    ),
                                    12.0,
                                    p.deep,
                                )
                                .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(div().flex().gap(px(4.0)).children((0..total).map(|i| {
                                div().w(px(15.0)).h(px(5.0)).rounded_full().bg(if i == cur {
                                    p.accent
                                } else {
                                    p.edge
                                })
                            }))),
                    )
                    .child(
                        s_label(title, if wide { 19.0 } else { 17.0 }, p.ink)
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(
                        s_label(body, if wide { 14.0 } else { 13.0 }, p.sub)
                            .line_height(px(if wide { 22.0 } else { 20.0 })),
                    )
                    .child(
                        div()
                            .mt(px(10.0))
                            .flex()
                            .gap(px(6.0))
                            .items_center()
                            .when(!last, |d| {
                                d.child(
                                    div()
                                        .id("v2-tour-skip")
                                        .cursor_pointer()
                                        .px(px(3.0))
                                        .py(px(7.0))
                                        .hover(move |s| s.bg(p.hover))
                                        .rounded(px(6.0))
                                        .child(s_label(
                                            tr_pair(lang, "Bỏ qua", "Skip"),
                                            12.0,
                                            p.mut_text,
                                        ))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.close_studio_dialog(cx)
                                        })),
                                )
                            })
                            .child(div().flex_1())
                            .when(cur > 0, |d| {
                                d.child(
                                    s_btn("v2-tour-prev", tr_pair(lang, "Quay lại", "Back"), p)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.studio.dialog =
                                                StudioDialog::Walkthrough { step: cur - 1 };
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                s_btn_primary(
                                    "v2-tour-next",
                                    if last {
                                        tr_pair(lang, "Hoàn tất", "Finish")
                                    } else {
                                        tr_pair(lang, "Tiếp theo", "Next")
                                    },
                                    p,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if last {
                                            this.close_studio_dialog(cx);
                                        } else {
                                            this.studio.dialog =
                                                StudioDialog::Walkthrough { step: cur + 1 };
                                            cx.notify();
                                        }
                                    },
                                )),
                            ),
                    ),
            );
        let anchor = self.studio.tour_bounds.clone();
        let scroll = self.studio.inspector_scroll.clone();
        let overlay = canvas(
            move |bounds, window, cx| {
                let mut focus = anchor.get();
                if matches!(
                    target,
                    TourTarget::Dpi | TourTarget::Actuation | TourTarget::RapidTrigger
                ) && let Some(rect) = focus
                {
                    let panel = scroll.bounds();
                    let old = scroll.offset();
                    let y = (old.y + panel.top() + px(10.0) - rect.top())
                        .clamp(-scroll.max_offset().y, px(0.0));
                    if (y - old.y).abs() > px(0.5) {
                        scroll.set_offset(point(old.x, y));
                        window.request_animation_frame();
                    }
                    focus = Some(rect.intersect(&panel));
                }
                let focus = focus
                    .filter(|r| !r.is_empty())
                    .map(|r| r.dilate(px(4.0)).intersect(&bounds.dilate(px(-2.0))));
                let card_size = card.layout_as_root(
                    bounds.size.map(gpui::AvailableSpace::Definite),
                    window,
                    cx,
                );
                let origin = tour_position(bounds, focus, card_size);
                card.prepaint_at(origin, window, cx);
                (focus, card)
            },
            move |bounds, (focus, mut card), window, cx| {
                let shade = rgb(0x071812).alpha(0.60);
                if let Some(r) = focus {
                    for (x, y, w, h) in [
                        (
                            bounds.left(),
                            bounds.top(),
                            bounds.size.width,
                            r.top() - bounds.top(),
                        ),
                        (
                            bounds.left(),
                            r.bottom(),
                            bounds.size.width,
                            bounds.bottom() - r.bottom(),
                        ),
                        (
                            bounds.left(),
                            r.top(),
                            r.left() - bounds.left(),
                            r.size.height,
                        ),
                        (
                            r.right(),
                            r.top(),
                            bounds.right() - r.right(),
                            r.size.height,
                        ),
                    ] {
                        window.paint_quad(gpui::fill(Bounds::new(point(x, y), size(w, h)), shade));
                    }
                    window.paint_quad(
                        gpui::fill(r, Rgba::default())
                            .border_widths(px(2.))
                            .border_color(p.accent)
                            .corner_radii(px(12.)),
                    );
                } else {
                    window.paint_quad(gpui::fill(bounds, shade));
                }
                card.paint(window, cx);
            },
        )
        .size_full();
        div()
            .id("v2-tour-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_studio_dialog(cx)),
            )
            .child(overlay)
            .into_any_element()
    }
}

fn tour_position(
    bounds: Bounds<Pixels>,
    focus: Option<Bounds<Pixels>>,
    card: Size<Pixels>,
) -> Point<Pixels> {
    let safe = bounds.dilate(px(-14.));
    let r = focus.unwrap_or(bounds);
    let gap = px(16.);
    let mut x = r.center().x - card.width / 2.;
    let mut y = r.center().y - card.height / 2.;
    if r.right() + gap + card.width <= safe.right() {
        x = r.right() + gap;
    } else if r.left() - gap - card.width >= safe.left() {
        x = r.left() - gap - card.width;
    } else if r.top() - gap - card.height >= safe.top() {
        y = r.top() - gap - card.height;
    } else if focus.is_some() {
        y = r.bottom() + gap;
    }
    point(
        x.min(safe.right() - card.width).max(safe.left()),
        y.min(safe.bottom() - card.height).max(safe.top()),
    )
}

#[cfg(test)]
mod tour_tests {
    use super::*;

    #[test]
    fn tour_card_clears_the_active_control_in_both_layouts() {
        for (w, h, rail, inspector, card_w) in [
            (1000., 701., 78., 350., 308.),
            (1440., 900., 285., 470., 384.),
        ] {
            let window = Bounds::new(point(px(0.), px(0.)), size(px(w), px(h)));
            let card_size = size(px(card_w), px(228.));
            for (x, y, width, height) in [
                (2., 55., rail, h - 57.),
                (rail, 160., w - rail - inspector, 300.),
                (w - inspector, 55., inspector - 2., h - 57.),
                (rail + 6., h - 104., w - rail - inspector - 12., 80.),
            ] {
                let target = Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
                let card = Bounds::new(tour_position(window, Some(target), card_size), card_size);
                assert_eq!(window.intersect(&card), card);
                assert!(target.intersect(&card).is_empty());
            }
        }
    }
}
