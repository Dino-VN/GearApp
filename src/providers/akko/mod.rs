//! Akko & MonsGeek Hall Effect keyboard provider (RongYuan RY5088 + YC3121).
//!
//! Protocol verified directly against production `web.akkogear.com` and `app.monsgeek.com`
//! bundles:
//! - Vendor IDs: `0x3151` (Akko/MonsGeek), `0x38EE` (TMR / PC HE), `0x39AB` (FUN60 Rev D / JP)
//! - Vendor HID Interface: `usage_page = 0xFFFF`, `usage = 0x02`, Feature Report ID `0x00` (64B)
//! - 2.4G Dongle framing (`0x4011`, `0x5026`, `0x502B`, `0x503B`, `0x38EE:0x0000`):
//!   `0xF7` status/battery/online/ready poll, `[0xF6, 0x0A]` target select, `[0xFC]` read notice.

mod catalog;
mod driver;
mod protocol;
mod transport;

pub use catalog::{default_keyboard_state, demo_devices};
pub use driver::discover;
pub use protocol::apply_yc3121_preset_to_keys;
#[cfg(test)]
pub(crate) use protocol::{decode_akko_keymap_entry, encode_akko_keymap_entry};

use crate::providers::ProviderSpec;

pub const PROVIDER: ProviderSpec = ProviderSpec {
    id: "akko",
    vids: catalog::RONGYUAN_VIDS,
    discover,
    demo_devices,
};
