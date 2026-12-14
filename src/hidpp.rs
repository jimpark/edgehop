//! Minimal HID++ 2.0 client: just enough to find Logitech devices and
//! change their Easy-Switch host channel.
//!
//! Every request is sent as a long report (0x11, 20 bytes):
//! `[report id, device index, feature index, function << 4 | sw id, params...]`.
//! Long reports work both through Unifying/Bolt receivers and over Bluetooth,
//! which only supports long reports.

use std::collections::HashSet;
use std::fmt;
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use hidapi::{DeviceInfo, HidApi, HidDevice};

pub const LOGITECH_VID: u16 = 0x046D;

const REPORT_SHORT: u8 = 0x10;
const REPORT_LONG: u8 = 0x11;
const LONG_LEN: usize = 20;
/// Software ID in the low nibble of byte 3. Any non-zero value works; it lets
/// us tell our replies apart from notifications the device sends on its own.
const SW_ID: u8 = 0x0A;

/// Device index for a device connected directly (Bluetooth or USB cable).
const DIRECT_INDEX: u8 = 0xFF;
/// Paired-device slots behind a Unifying or Bolt receiver.
const RECEIVER_SLOTS: RangeInclusive<u8> = 1..=6;

const FEATURE_DEVICE_NAME: u16 = 0x0005;
const FEATURE_CHANGE_HOST: u16 = 0x1814;

/// A receiver slot with nothing paired, or a sleeping device, never answers
/// on the long-report interface, so probing waits this long before moving on.
const PROBE_TIMEOUT: Duration = Duration::from_millis(400);
const REQUEST_TIMEOUT: Duration = Duration::from_millis(1000);

/// Whether this HID collection is a HID++ long-report interface:
/// usage page 0xFF00 on receivers and USB, 0xFF43 over Bluetooth.
pub fn is_hidpp_interface(info: &DeviceInfo) -> bool {
    info.vendor_id() == LOGITECH_VID
        && matches!(
            (info.usage_page(), info.usage()),
            (0xFF00, 0x0002) | (0xFF43, 0x0202)
        )
}

/// One opened HID++ interface: a receiver, or a directly connected device.
struct Interface {
    dev: HidDevice,
    product: String,
}

impl Interface {
    /// Drop anything already queued, so a stale report isn't taken as a reply.
    fn flush(&self) {
        let mut buf = [0u8; 64];
        while let Ok(n) = self.dev.read_timeout(&mut buf, 0) {
            if n == 0 {
                break;
            }
        }
    }

    /// Write one request without waiting for a reply. Returns byte 3, which
    /// the reply echoes.
    fn send(&self, index: u8, feature: u8, function: u8, params: &[u8]) -> Result<u8> {
        let mut msg = [0u8; LONG_LEN];
        msg[0] = REPORT_LONG;
        msg[1] = index;
        msg[2] = feature;
        msg[3] = (function << 4) | SW_ID;
        msg[4..4 + params.len()].copy_from_slice(params);
        self.dev.write(&msg).context("writing HID++ request")?;
        Ok(msg[3])
    }

    /// Send a request and wait for its reply. Returns the reply's parameters.
    fn request(
        &self,
        index: u8,
        feature: u8,
        function: u8,
        params: &[u8],
        timeout: Duration,
    ) -> Result<[u8; 16]> {
        self.flush();
        let fn_sw = self.send(index, feature, function, params)?;
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 64];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                bail!("no reply from device {index:#04x}");
            }
            let n = self
                .dev
                .read_timeout(&mut buf, left.as_millis().max(1) as i32)
                .context("reading HID++ reply")?;
            if n < 7 || buf[1] != index {
                continue;
            }
            match buf[0] {
                // HID++ 1.0 error, sent by a receiver for an empty slot.
                REPORT_SHORT if buf[2] == 0x8F && buf[3] == feature && buf[4] == fn_sw => {
                    bail!("HID++ 1.0 error {:#04x} from device {index:#04x}", buf[5]);
                }
                // HID++ 2.0 error.
                REPORT_SHORT | REPORT_LONG
                    if buf[2] == 0xFF && buf[3] == feature && buf[4] == fn_sw =>
                {
                    bail!("HID++ error {:#04x} from device {index:#04x}", buf[5]);
                }
                REPORT_SHORT | REPORT_LONG if buf[2] == feature && buf[3] == fn_sw => {
                    let mut p = [0u8; 16];
                    let len = (n - 4).min(16);
                    p[..len].copy_from_slice(&buf[4..4 + len]);
                    return Ok(p);
                }
                _ => {}
            }
        }
    }

    /// Ask the root feature where `feature` lives on this device.
    fn feature_index(&self, index: u8, feature: u16) -> Result<Option<u8>> {
        let p = self.request(index, 0, 0, &feature.to_be_bytes(), REQUEST_TIMEOUT)?;
        Ok((p[0] != 0).then_some(p[0]))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Keyboard,
    Pointer,
    Other(u8),
    Unknown,
}

impl Kind {
    /// From the device type returned by feature 0x0005, function 2.
    fn from_device_type(t: u8) -> Self {
        match t {
            0 | 2 => Kind::Keyboard,   // keyboard, numpad
            3..=5 => Kind::Pointer,    // mouse, trackpad, trackball
            other => Kind::Other(other),
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Kind::Keyboard => f.pad("keyboard"),
            Kind::Pointer => f.pad("mouse"),
            Kind::Other(t) => f.pad(&format!("type {t}")),
            Kind::Unknown => f.pad("unknown"),
        }
    }
}

/// Current Easy-Switch state. `current` is 1-based, matching the buttons.
pub struct HostInfo {
    pub count: u8,
    pub current: u8,
}

/// A HID++ 2.0 device found behind a receiver or connected directly.
pub struct Device {
    interface: Rc<Interface>,
    index: u8,
    pub name: String,
    pub kind: Kind,
    change_host: Option<u8>,
}

impl Device {
    pub fn connection(&self) -> String {
        if self.index == DIRECT_INDEX {
            format!("direct ({})", self.interface.product)
        } else {
            format!("{}, slot {}", self.interface.product, self.index)
        }
    }

    pub fn supports_switch(&self) -> bool {
        self.change_host.is_some()
    }

    pub fn host_info(&self) -> Result<HostInfo> {
        let fi = self
            .change_host
            .ok_or_else(|| anyhow!("{} has no Easy-Switch support", self.name))?;
        let p = self.interface.request(self.index, fi, 0, &[], REQUEST_TIMEOUT)?;
        Ok(HostInfo {
            count: p[0],
            current: p[1] + 1,
        })
    }

    /// Switch to a 1-based channel. The device drops this connection right
    /// away, so no reply is expected.
    pub fn switch_to(&self, channel: u8) -> Result<()> {
        let fi = self
            .change_host
            .ok_or_else(|| anyhow!("{} has no Easy-Switch support", self.name))?;
        self.interface.flush();
        self.interface.send(self.index, fi, 1, &[channel - 1])?;
        Ok(())
    }
}

/// Find every HID++ 2.0 device on every Logitech HID++ interface.
pub fn find_devices(api: &HidApi) -> Vec<Device> {
    let mut seen = HashSet::new();
    let mut devices = Vec::new();
    for info in api.device_list().filter(|i| is_hidpp_interface(i)) {
        // macOS lists the same device once per collection.
        if !seen.insert(info.path().to_owned()) {
            continue;
        }
        let dev = match info.open_device(api) {
            Ok(dev) => dev,
            Err(e) => {
                eprintln!(
                    "warning: cannot open {} ({:04x}:{:04x}): {e}",
                    info.product_string().unwrap_or("?"),
                    info.vendor_id(),
                    info.product_id()
                );
                continue;
            }
        };
        let interface = Rc::new(Interface {
            dev,
            product: info
                .product_string()
                .unwrap_or("Logitech device")
                .to_string(),
        });
        // A directly connected device answers at 0xFF. A receiver doesn't,
        // so then try its paired slots.
        if let Some(d) = probe(&interface, DIRECT_INDEX) {
            devices.push(d);
            continue;
        }
        devices.extend(RECEIVER_SLOTS.filter_map(|i| probe(&interface, i)));
    }
    devices
}

fn probe(interface: &Rc<Interface>, index: u8) -> Option<Device> {
    // Root feature, function 1 (getProtocolVersion). HID++ 1.0 devices and
    // receivers reply with an error instead.
    let p = interface
        .request(index, 0, 1, &[0, 0, 0x5A], PROBE_TIMEOUT)
        .ok()?;
    if p[0] < 2 {
        return None;
    }
    let name_fi = interface
        .feature_index(index, FEATURE_DEVICE_NAME)
        .ok()
        .flatten();
    let name = name_fi
        .and_then(|fi| read_name(interface, index, fi).ok())
        .unwrap_or_else(|| format!("device at {index:#04x}"));
    let kind = name_fi
        .and_then(|fi| interface.request(index, fi, 2, &[], REQUEST_TIMEOUT).ok())
        .map_or(Kind::Unknown, |p| Kind::from_device_type(p[0]));
    let change_host = interface
        .feature_index(index, FEATURE_CHANGE_HOST)
        .ok()
        .flatten();
    Some(Device {
        interface: Rc::clone(interface),
        index,
        name,
        kind,
        change_host,
    })
}

fn read_name(interface: &Interface, index: u8, fi: u8) -> Result<String> {
    let len = interface.request(index, fi, 0, &[], REQUEST_TIMEOUT)?[0] as usize;
    let mut bytes = Vec::with_capacity(len);
    while bytes.len() < len {
        let chunk = interface.request(index, fi, 1, &[bytes.len() as u8], REQUEST_TIMEOUT)?;
        let take = (len - bytes.len()).min(chunk.len());
        bytes.extend_from_slice(&chunk[..take]);
    }
    Ok(String::from_utf8_lossy(&bytes)
        .trim_end_matches('\0')
        .trim()
        .to_string())
}
