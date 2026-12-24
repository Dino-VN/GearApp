# GearApp

GearApp là ứng dụng macOS và Windows để theo dõi, cấu hình chuột và bàn phím gaming. Ứng dụng chạy cục bộ, không yêu cầu tài khoản và đọc, ghi thiết lập trực tiếp qua HID.

## Tính năng

- Tự nhận diện thiết bị khi cắm USB hoặc kết nối qua đầu thu 2.4 GHz.
- Theo dõi pin, trạng thái sạc, kết nối và phiên bản firmware tùy thiết bị.
- Tinh chỉnh DPI, polling rate, profile, LOD, debounce và cảm biến trên chuột.
- Tùy chỉnh điểm kích hoạt, Rapid Trigger, phím tắt, keymap và RGB trên bàn phím Hall Effect và bàn phím cơ.
- Chạy nền ở menu bar hoặc system tray, kèm thông báo pin yếu, trạng thái sạc và thay đổi DPI.
- Cập nhật từ GitHub Releases khi có bản mới.

## Thiết bị được hỗ trợ

### Chuột

#### ATK, VXE và MAD R

Hỗ trợ hơn 200 mã phần cứng thuộc các dòng ATK, VXE và MAD R, gồm:

- ATK A9, A9 Mini, A9 Air, A9 Plus, A9 Ultimate và A9 Ultra Max
- ATK F1, F1 V3, F1 Ultimate, F1 Extreme, F1 Ultra Max và F1 Leviatan
- ATK X1, X1 Air, X1 SE, X1 Ultimate, X1 Extreme và X1 Ultra Max
- ATK ZERO, ZERO EX, Ghost, PHANTOM, Duckbill, U2, Y9, Z1, Flux 9 và ARC 01
- VXE R1, R1 S, R1 SE+, R1 Ultra, R1 Pro Max, R2 SE và V3
- MAD R, MAD R+, MAD R MAJOR và MAD R MAJOR+

Hỗ trợ kết nối có dây, 2.4 GHz và NearLink tùy model. Các bản khác revision, màu sắc hoặc kiểu kết nối có thể hiển thị thành biến thể riêng.

#### Logitech

- Logitech G502 X
- Logitech G502 X Lightspeed
- Logitech G502 X Plus
- Logitech G502 HERO
- Logitech G502 Lightspeed
- Logitech G502 Proteus Spectrum
- Logitech G502 Proteus Core

### Bàn phím

#### Akko và MonsGeek

- Akko MOD 007B HE, MOD 007B HE 8K, MOD 007B ISO HE và MOD 007B ISO HE 8K
- Akko MOD 007B V3 HE, MOD 007S HE, MOD 007 ISO HE, MOD 007 PC HE và MOD 007S V3 HE
- Akko MOD 007 V5 HE và MOD 007 V5 HE TMR
- MonsGeek FUN60, FUN60 PRO, FUN60 PRO Tri-Mode, FUN60 MAX, FUN60 Ultra và FUN60 Ultra TMR

#### AULA

- AULA F75 và F75 Pro
- AULA F87 và F87 Pro
- AULA F99 và F99 Pro
- AULA F68
- AULA S75 Pro

#### MCHOSE

- G75 Pro, G75 V2 (1K), G87 và G87 V2 (1K)
- G98, G98 Pro, G98 V2, GX87 và GX87 V2
- K87, K99, K99 V2 và KX75
- X75, X75 V2, UT98, Z75 và Z75S

#### Royal Kludge

- RK84 Single Backlight
- RK84 RGB
- RK84 Pro RGB
- RK84 RGB Wired
- RK84 RGB ISO

#### Zuoya

- Zuoya GMK87 (USB-C và 2.4 GHz)

Danh sách trên là các model đã có nhận diện trong phiên bản hiện tại. Mức hỗ trợ có thể khác nhau giữa các revision, VID/PID và firmware.

## Tải và sử dụng

Tải bản mới nhất cho **macOS (Apple Silicon / Intel)** hoặc **Windows 64-bit** tại [GitHub Releases](https://github.com/Dino-VN/GearApp/releases).

### Build nhanh khi phát triển

```sh
cargo build-fast
cargo run-fast
```

Hoặc chạy qua script có sẵn với `GEARAPP_FAST_RELEASE=1 ./run-local.sh` trên macOS/Linux, hoặc
`$env:GEARAPP_FAST_RELEASE = "1"; .\run-local.ps1` trên PowerShell Windows. Profile này tắt ThinLTO và bật incremental để vòng lặp build nhanh hơn. Bản phát hành vẫn dùng profile `release` để giữ tối ưu ThinLTO.

Trên macOS, lần đầu sử dụng một số đầu thu HID có thể cần cấp quyền **Input Monitoring** cho GearApp. Vào **System Settings → Privacy & Security → Input Monitoring**, bật quyền cho GearApp rồi mở lại ứng dụng.

## Giới hạn

- GearApp không cập nhật firmware cho thiết bị.
- Tính năng RGB, macro, keymap, profile, polling rate và Hall Effect phụ thuộc vào firmware của từng model.

Nếu model của bạn chưa có trong danh sách hoặc không được nhận diện, hãy mở [issue trên GitHub](https://github.com/Dino-VN/GearApp/issues) kèm tên in trên thiết bị, kiểu kết nối, hệ điều hành và ảnh chụp màn hình lỗi.

## Giấy phép

GearApp được phát hành theo giấy phép MIT.
