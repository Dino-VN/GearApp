# GearApp

GearApp là ứng dụng Windows, macOS và Linux để theo dõi, cấu hình chuột và bàn phím gaming. Ứng dụng chạy cục bộ, không cần tài khoản, đọc và ghi thiết lập trực tiếp với thiết bị qua HID.

**[Tải bản mới nhất](https://github.com/Dino-VN/GearApp/releases/latest)**

![Trang chỉnh DPI của chuột trong GearApp](docs/chuot.png)

## Tính năng

- Tự nhận thiết bị khi cắm USB hoặc kết nối qua đầu thu 2.4 GHz.
- Xem pin, trạng thái sạc, kiểu kết nối và firmware, tùy thiết bị.
- Chỉnh, thêm và xóa mức DPI. Số mức tối đa là 5, 6 hoặc 8, tùy chuột.
- Chỉnh polling rate, profile, LOD, debounce, cảm biến, đèn và chức năng nút chuột.
- Chỉnh phím, điểm kích hoạt, Rapid Trigger và đèn RGB trên bàn phím Hall Effect và bàn phím cơ.
- Chức năng phím và nút chuột chỉ được ghi vào thiết bị khi bạn bấm **Áp dụng**.
- Xem chuột bằng mô hình 3D hoặc ảnh sản phẩm, đổi được theo màu vỏ. Mô hình và ảnh được tải về khi cắm chuột lần đầu, sau đó không cần mạng.
- Hiện pin ngay trên thanh taskbar Windows hoặc menu bar macOS. Có thể kéo để sắp xếp và ẩn bớt thiết bị.
- Chạy nền, khởi động cùng máy, báo pin yếu, sạc và đổi DPI.
- Tự cập nhật từ GitHub Releases. Bản mới được chạy thử trước khi thay bản đang dùng.

![Trang chỉnh điểm kích hoạt của bàn phím từ trong GearApp](docs/ban-phim.png)

## Tải và cài đặt

| Hệ điều hành | Tải file |
|---|---|
| Windows 64-bit | `GearApp-…-windows-x64-setup.exe` |
| macOS 14.4 trở lên, chip Apple | `GearApp-…-macos-arm64.dmg` |
| macOS 14.4 trở lên, chip Intel | `GearApp-…-macos-x64.dmg` |
| Linux 64-bit, từ Ubuntu 24.04, Fedora 40 hoặc Arch | `GearApp-…-linux-x64.AppImage` |

Các file `GearApp-windows-x64.zip` và `.tar.gz` dành cho phần tự cập nhật, bạn không cần tải.

GearApp chưa có chữ ký số của Microsoft hay Apple nên hệ điều hành có thể cảnh báo ở lần mở đầu tiên:

- **Windows:** trong bảng SmartScreen, chọn **More info → Run anyway**.
- **macOS:** mở GearApp một lần, rồi vào **System Settings → Privacy & Security** và chọn **Open Anyway**.

Trên macOS, một số thiết bị còn cần quyền **Input Monitoring**. Vào **System Settings → Privacy & Security → Input Monitoring**, bật cho GearApp rồi mở lại ứng dụng.

Trên Linux, cho phép tệp AppImage chạy (`chmod +x GearApp-*.AppImage`) rồi mở nó và chọn **Cài đặt**. GearApp được cài vào `~/.local/share/gearapp` trong thư mục của bạn, thêm biểu tượng vào menu ứng dụng và lệnh `gearapp` vào `~/.local/bin`, không cần mật khẩu. Cài xong có thể xóa tệp AppImage, các bản sau cập nhật ngay trong ứng dụng.

- **Chạy nền:** đóng cửa sổ thì GearApp vẫn theo dõi pin và DPI, kể cả khi desktop không có khay hệ thống như GNOME. Mở lại từ menu ứng dụng; muốn thoát hẳn, bấm chuột phải vào biểu tượng trong menu rồi chọn **Thoát GearApp**.
- **Pin trên thanh:** bấm **Thêm** ở **Cài đặt → Chung → Thanh trạng thái**. Với KDE Plasma 6 và Cinnamon, widget hiện ngay trên thanh; với GNOME 45 trở lên, đăng xuất rồi đăng nhập lại; với Noctalia 5.4 trở lên, chọn GearApp trong danh sách widget của thanh. Lăn chuột trên widget để đổi mức DPI. Cũng ở mục đó, tắt thiết bị nào thì thiết bị đó không hiện trên thanh nữa. Widget được cập nhật cùng ứng dụng.
- **Phím tắt và script:** `gearapp --dpi next`, `gearapp --dpi 1600`, `gearapp --profile 2`, `gearapp --status` (JSON). Xem tất cả bằng `gearapp --help`. `--dpi 1600` chuyển sang mức có sẵn 1600 DPI; nếu không có, mức đang dùng được đổi thành 1600. Ví dụ với tệp cấu hình `hyprland.conf`: `bind = SUPER, F1, exec, gearapp --dpi next`.
- **Quyền thiết bị:** Linux mặc định chỉ cho root cấu hình chuột và bàn phím. Bấm **Cấp quyền** trong GearApp và nhập mật khẩu quản trị một lần. GearApp thêm quy tắc udev `/etc/udev/rules.d/70-gearapp.rules`, chỉ cho các hãng được hỗ trợ.
- **Khay hệ thống:** cần một thanh có tray, như KDE, Waybar (module `tray`), Noctalia, hoặc GNOME với tiện ích AppIndicator. Không có tray thì GearApp vẫn chạy nền.
- **Gỡ:** chạy `~/.local/share/gearapp/app/setup --uninstall`. Các cài đặt vẫn nằm ở `~/.config/gearapp`.

Bản macOS đã được chạy thử trên macOS 15 và 26, chưa thử được trên macOS 14. Máy dùng macOS 12 đến 14.3 tải [bản 2.1.7](https://github.com/Dino-VN/GearApp/releases/tag/v2.1.7), bản cuối cùng cho các hệ điều hành này.

## Thiết bị được hỗ trợ

Mức hỗ trợ có thể khác nhau giữa các phiên bản phần cứng và firmware. GearApp 2.0 được viết lại từ đầu, nhiều model mới chỉ được kiểm tra bằng thiết bị giả lập. Nếu gặp lỗi, hãy [báo cho chúng tôi](https://github.com/Dino-VN/GearApp/issues).

### Chuột

#### ATK, VXE và MAD R

Nhận hơn 200 mã phần cứng, gồm các dòng:

- **ATK A9:** A9, A9 Mini, A9 Air, A9 SE, A9 Plus, A9 Pro Max, A9 Ultimate, A9 Ultra và A9 Ultra Max
- **ATK F1:** F1, F1 Pro, F1 Pro Max, F1 Ultra, F1 Ultra Max, F1 Ultimate, F1 Extreme, F1 Leviatan, F1 V3 và Dragonfly F1
- **ATK X1:** X1, X1 Air, X1 SE, X1 Lite, X1 Pro, X1 Pro Max, X1 Ultra, X1 Ultra Max, X1 Ultimate và X1 Extreme
- **ATK khác:** ZERO, ZERO EX, Ghost, PHANTOM, Duckbill, FIERCE X, U2, Y9, Z1, Flux 9 và ARC 01
- **VXE:** R1, R1 S, R1 SE, R1 SE+, R1 Pro, R1 Pro Max, R1 Ultra, R2 SE, V3 và X3
- **MAD:** MAD R, MAD R+, MAD R MAJOR và MAD R MAJOR+

Kết nối có dây, 2.4 GHz hoặc NearLink tùy model.

#### Logitech

- G102 và G203, bản Prodigy và Lightsync: chỉnh được hiệu ứng, màu và tốc độ đèn LED, bản Lightsync chọn được màu riêng cho từng đèn trong 3 đèn **(mới, chưa thử trên chuột thật)**
- Signature M650 và M650 L, qua đầu thu Logi Bolt hoặc Bluetooth: DPI, pin và chức năng của nút giữa, lùi, tiến. Mỗi nút chỉ nhận được chức năng của một nút chuột khác. Chuột không có bộ nhớ, nên GearApp phải đang chạy để gửi lại thiết lập khi chuột kết nối. Hãy tắt Logi Options+ để hai phần mềm không ghi đè nhau **(mới, chưa thử trên chuột thật)**
- G403 Prodigy, G403 Wireless và G403 HERO, chỉnh được đèn LED **(mới, chưa thử trên chuột thật)**
- G502 HERO, G502 Lightspeed, G502 Proteus Core và G502 Proteus Spectrum
- G502 X, G502 X Lightspeed và G502 X Plus

Đèn LED của G502 HERO, Lightspeed, Proteus Spectrum và G502 X Plus: tắt, sáng tĩnh, đổi màu, nhịp thở, kèm độ sáng và tốc độ. Mọi đèn trên chuột sáng giống nhau. Proteus Core chỉ có một màu. G502 X và G502 X Lightspeed không có đèn RGB **(mới, chưa thử trên chuột thật)**

#### Attack Shark

**Mới.** Phần này mới chạy với chuột mô phỏng, chưa thử trên chuột thật.

- X11, X11 SE, R1, X3 và X6: DPI, tần số quét, cảm biến, thời gian ngủ, chức năng nút, đèn và pin
- R6 và R5 Ultra: DPI, tần số quét đến 8K, cảm biến, 3 hồ sơ và pin. Đổi được chức năng 5 nút, trừ nút DPI
- X3 và X6 có lô báo cùng một mã. GearApp nhận ra chúng qua cáp, mã riêng hoặc bảng nút. Khi vẫn chưa chắc, bạn chọn ở mục **Đây là chuột nào?** trong phần cảm biến của chuột
- Mẫu khác dùng đầu thu 2.4 GHz của Attack Shark: GearApp chỉ cho chỉnh những gì đọc được từ chuột. Có mẫu chỉ hiện tên và pin

Khi dùng không dây, chuột đang ngủ không trả lời. Di chuyển chuột để GearApp đọc cài đặt.

#### A4Tech Bloody

**Mới.** Phần này mới chạy với chuột mô phỏng, chưa thử trên chuột thật.

- Bloody A60 và A70: DPI, tần số quét, độ sáng đèn, hiệu ứng đèn, chống dội phím và chức năng nút, trừ nút trái. Có mô hình 3D

Hiệu ứng đèn, chống dội phím và chức năng nút chỉ hiện khi phần mềm Bloody đã từng lưu cài đặt vào chuột.

### Bàn phím

#### EDRA

- **Mới:** EK308 RGB, dùng qua dây. Chỉnh được đèn, màu từng phím, chức năng phím và khóa phím Windows. Bàn phím không cho đọc lại thiết lập, nên GearApp bắt đầu từ giá trị mặc định của hãng. EK308 Plus là bàn phím khác và chưa được hỗ trợ.

#### Akko và MonsGeek

- **Akko MOD 007B:** HE, HE 8K, ISO HE, ISO HE 8K và V3 HE
- **Akko MOD 007S:** HE và V3 HE
- **Akko MOD 007:** HE, ISO HE, PC HE, V5 HE và V5 HE TMR
- **MonsGeek FUN60:** FUN60, PRO, PRO Tri-Mode, MAX, Ultra và Ultra TMR

#### AULA

- F68, F75, F75 Pro, F87, F87 Pro, F99, F99 Pro, H108 và S75 Pro

#### MCHOSE

- **G:** G75 Pro, G75 V2 (1K), G87, G87 V2 (1K), G98, G98 Pro và G98 V2
- **GX:** GX87 và GX87 V2
- **K:** K87, K99, K99 V2 và KX75
- **Khác:** X75, X75 V2, UT98, Z75 và Z75S

AULA và MCHOSE dùng được cả qua dây lẫn đầu thu 2.4 GHz.

#### Royal Kludge

- RK84, RK84 RGB, RK84 RGB Wired, RK84 RGB ISO và RK84 Pro RGB

#### Zuoya

- GMK87: đèn và chức năng phím, cả lớp Fn. **Mới:** đọc lại phím và màu đèn từ bàn phím, gán được phím nhạc, chuột, Bluetooth và núm xoay. Chưa thử trên máy thật

#### VGN

- **Mới:** N75 PRO, dùng qua dây. Chỉ chỉnh được đèn, vì chưa rõ lệnh đổi chức năng phím. Chưa thử trên máy thật.

#### Chỉ hiện trong danh sách

- Bàn phím "Gaming KB" chip Sino Wealth, mã USB `258A:003A`, như Zifriend ZA981. Bàn phím này không có lệnh để phần mềm đổi đèn hay phím, nên hãy chỉnh bằng tổ hợp phím Fn. Chưa thử trên máy thật.

## Macro

**Mới.** Phần ghi vào thiết bị mới chạy với thiết bị mô phỏng, chưa thử trên máy thật.

- Bàn phím Akko, MonsGeek, AULA trừ F68, và MCHOSE UT98, G98 V2
- Chuột ATK, VXE, MAD R, và Attack Shark X11, X11 SE, X3, R6, R5 Ultra
- Có thể xuất macro ra tệp để chia sẻ và nhập từ tệp

## Giới hạn

- GearApp không cập nhật firmware cho thiết bị.
- RGB, macro, keymap, profile, polling rate và Hall Effect phụ thuộc vào firmware của từng model.

Nếu thiết bị của bạn chưa có trong danh sách hoặc không được nhận, hãy mở [issue trên GitHub](https://github.com/Dino-VN/GearApp/issues) kèm tên in trên thiết bị, kiểu kết nối, hệ điều hành và ảnh chụp màn hình.

## Báo lỗi và quyền riêng tư

GearApp tự gửi báo cáo tới [Sentry](https://sentry.io) (máy chủ ở EU) khi app bị đóng do lỗi hoặc bị treo, cập nhật không được, thiết bị từ chối lệnh hay không được nhận, không đọc hoặc lưu được cài đặt, hoặc không tải được mô hình 3D. Tắt tại Cài đặt > Báo lỗi > **Tự gửi báo cáo lỗi**. Bạn cũng có thể tự viết và gửi báo cáo ở đó.

- Báo cáo gồm lỗi, phiên bản GearApp, hệ điều hành, tên card đồ họa (với máy Mac là kiểu máy và chip), cùng tên, kiểu kết nối, mã USB và firmware của các thiết bị đang kết nối. Kèm theo là tình trạng của app (trang đang mở, đã chạy bao lâu, ngôn ngữ, các cài đặt chung, trạng thái cập nhật, mã các báo cáo trong ngày), các thông báo lỗi app vừa hiện và tối đa 40 thao tác gần nhất, như "SetPollingRate to ATK A9" cùng giá trị vừa đặt. Báo cáo về cập nhật có thêm nơi đặt app. Báo cáo về lệnh bị từ chối có thêm các thiết lập của thiết bị đó, như DPI, và diễn biến gửi lệnh qua USB: mã lệnh, độ dài, thời gian và mã trạng thái thiết bị trả về, không có nội dung gói tin. Lệnh về phím, núm xoay và macro chỉ có tên lệnh, không có giá trị. Nếu một chuột hoặc bàn phím thuộc hãng GearApp hỗ trợ mà không được nhận, app gửi tên, mã USB, các cổng giao tiếp, bản mô tả gói tin (HID descriptor) của nó và diễn biến lần tìm gần nhất, mỗi mẫu một lần.
- Khi tự viết báo cáo, bạn chọn loại lỗi để gửi kèm thông tin của loại đó. Ví dụ, **Không nhận thiết bị** gửi tên và mã của các chuột, bàn phím đang nối với máy. **Thiết bị chạy sai** gửi các thiết lập của thiết bị đang kết nối và lệnh nó từ chối gần nhất, nếu có. App ghi rõ gửi kèm gì ở dưới ô viết.
- Báo cáo không có nội dung macro, chức năng gán cho phím, phím bạn gõ hay số sê-ri. Tên thư mục người dùng được bỏ khỏi đường dẫn.
- Mỗi báo cáo có một mã, xem lại ở cùng trang. Khi mở issue, hãy ghi kèm mã này.

## Xem thử không cần thiết bị

Vào Cài đặt > Chung và bật **Chế độ Demo**. GearApp hiện các thiết bị mẫu, kể cả khi máy đang cắm chuột hoặc bàn phím thật. Thay đổi trong Demo không gửi tới thiết bị của bạn.

## Dành cho người phát triển

GearApp 2 được viết bằng [Blood](https://github.com/anomalyco/blood) 0.0.30 và nằm ở nhánh `v2`. Bản Rust cũ (0.4.8 trở về trước) nằm ở nhánh `v1`.

Cần có Blood, Clang, `hidapi` và `libsodium`. Trên Linux và macOS, chạy `sh scripts/install-blood.sh` để cài đúng phiên bản Blood và tải các gói phụ thuộc. Thêm `$HOME/.blood/bin` vào `PATH` nếu cần.

Trên Linux, giao diện cần Clang 19 trở lên, trình điều khiển Vulkan và `wgpu-native` v29. Chạy `sh scripts/install-linux-deps.sh` trên Ubuntu, Debian, Fedora hoặc Arch Linux để cài các thư viện cần thiết. Script dùng `sudo` để cài `wgpu-native` vào `/usr/local`. Bản phát hành dùng `wgpu-native` tự build bằng `scripts/build-wgpu.sh` để tốn ít VRAM hơn; khi phát triển thì không cần.

```sh
blood run -- --demo                   # chạy thử với thiết bị mẫu, không cần phần cứng
blood build gearapp.main -o gearapp   # build
blood check                           # kiểm tra kiểu
bash scripts/test-all.sh              # chạy toàn bộ test
```

- `src/app`: trạng thái, thiết lập, cập nhật và tác vụ nền
- `src/devices`: nhận USB, chung cho mọi thiết bị
- `src/devices/mouse`: giao thức chuột
- `src/devices/keyboard`: giao thức bàn phím
- `src/models`: mô hình 3D, màu vỏ và ảnh của chuột
- `assets/photos`: ảnh sản phẩm, tên file là `<dòng chuột>-<màu>.webp`. Ứng dụng tải ảnh từ thư mục này khi cần rồi giữ lại trên máy
- `src/ui`: giao diện
- `native`: phần C và Objective-C, chia theo `windows` (taskbar, thanh tiêu đề, lần mở đầu tiên), `macos` (menu bar), `linux` (khay hệ thống, quyền thiết bị) và `common` (dùng chung)
- `packaging`: tạo bộ cài cho [Windows](packaging/windows/build-setup.ps1), [macOS](packaging/macos/build-dmg.sh) và [Linux](packaging/linux/build-appimage.sh)
- `scripts/release.sh`: kiểm tra rồi phát hành một phiên bản bằng một lệnh; GitHub build bản Windows, macOS, Linux và ký hai bản đầu

## Giấy phép

GearApp được phát hành theo [giấy phép MIT](LICENSE). Giấy phép này không áp dụng cho ảnh trong `assets/photos`: ảnh sản phẩm thuộc về ATK, VXE, Attack Shark, Logitech và A4Tech Bloody.

Giấy phép MIT cũng không áp dụng cho mô hình 3D trong `assets/models`. Các mô hình này [giữ mọi quyền](assets/models/LICENSE): chỉ được dùng trong GearApp, không được trích xuất, chia sẻ lại, sửa đổi hay dùng trong ứng dụng khác khi chưa được cho phép.

