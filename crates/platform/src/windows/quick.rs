//! What the bar's quick settings card reads and changes: the volume, the screen's brightness,
//! the Wi-Fi and Bluetooth radios, and the wireless networks in reach. All of it blocks for a
//! moment: background thread.

use std::ffi::c_void;

use parking_lot::Mutex;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager, TetheringOperationalState,
};
use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BluetoothFindDeviceClose,
    BluetoothFindFirstDevice, BluetoothFindNextDevice,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY};
use windows::Win32::Graphics::Gdi::{GetDC, HDC, ReleaseDC};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCommunications,
    eConsole, eMultimedia, eRender,
};
use windows::Win32::NetworkManagement::WiFi::{
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
    WlanCloseHandle, WlanConnect, WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList,
    WlanOpenHandle, WlanScan, dot11_BSS_type_infrastructure, wlan_connection_mode_profile,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::ColorSystem::{GetDeviceGammaRamp, SetDeviceGammaRamp};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::{GUID, PCSTR, PCWSTR, s, w};

use arke_core::wide;

/// `IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS` and its `SET`: a laptop screen's own backlight.
const QUERY_BRIGHTNESS: u32 = 0x0023_0498;
const SET_BRIGHTNESS: u32 = 0x0023_049c;

/// The speakers' volume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// From 0 to 1.
    pub level: f32,
    /// Silenced.
    pub muted: bool,
}

/// A wireless network in reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    /// Its name.
    pub name: String,
    /// Percent.
    pub signal: u32,
    /// It asks for a password.
    pub secured: bool,
    /// The saved profile it can be joined with; empty when this PC never joined it.
    pub profile: String,
    /// This PC is on it.
    pub connected: bool,
}

/// A sound output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// By which it is chosen.
    pub id: String,
    /// What Windows calls it.
    pub name: String,
    /// The one sound goes to.
    pub current: bool,
}

/// A paired Bluetooth device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Its name.
    pub name: String,
    /// In use now.
    pub connected: bool,
}

/// What the card shows.
#[derive(Clone, Debug, Default, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct Quick {
    /// `None` with no speakers.
    pub volume: Option<Volume>,
    /// Percent; `None` when the screen's can't be set.
    pub brightness: Option<u8>,
    /// Whether Wi-Fi is on; `None` without a wireless card.
    pub wifi: Option<bool>,
    /// The same for Bluetooth.
    pub bluetooth: Option<bool>,
    /// The networks in reach, the joined one first, then by signal.
    pub networks: Vec<Network>,
    /// Windows refused the list (it asks for the location permission to list networks).
    pub networks_refused: bool,
    /// The sound outputs.
    pub outputs: Vec<Output>,
    /// The paired Bluetooth devices, those in use first.
    pub devices: Vec<Device>,
    /// The power mode is "best efficiency".
    pub saver: bool,
    /// Live captions are showing.
    pub captions: bool,
    /// The screen's colors are warmed; None when the screen takes no ramp.
    pub night_light: Option<bool>,
    /// This PC is sharing its connection; None when it can't.
    pub hotspot: Option<bool>,
    /// Nearby sharing is on.
    pub nearby: bool,
}

/// One of the two radios the card switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wireless {
    /// Wi-Fi.
    Wifi,
    /// Bluetooth.
    Bluetooth,
}

fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: COM is initialized by the caller; the enumerator is part of Windows.
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
    // SAFETY: a plain call.
    let speakers = unsafe { devices.GetDefaultAudioEndpoint(eRender, eMultimedia) }?;
    // SAFETY: a plain call.
    unsafe { speakers.Activate(CLSCTX_ALL, None) }
}

fn volume() -> Option<Volume> {
    let endpoint = endpoint().ok()?;
    // SAFETY: a plain call.
    let level = unsafe { endpoint.GetMasterVolumeLevelScalar() }.ok()?;
    // SAFETY: as above.
    let muted = unsafe { endpoint.GetMute() }.ok()?.as_bool();
    Some(Volume { level, muted })
}

/// Turns the speakers up or down by `by` (of 1), which also ends their silence when turned up.
/// Returns what they are at.
pub fn nudge_volume(by: f32) -> Option<Volume> {
    let _com = crate::windows::fileops::Com::init().ok()?;
    let now = volume()?;
    let wanted = Volume {
        level: (now.level + by).clamp(0., 1.),
        muted: now.muted && by <= 0.,
    };
    set_volume(wanted);
    Some(wanted)
}

/// Sets the speakers' volume, from 0 to 1, and whether they are silenced.
pub fn set_volume(volume: Volume) {
    let Ok(_com) = crate::windows::fileops::Com::init() else {
        return;
    };
    let set = endpoint().and_then(|endpoint| {
        let level = volume.level.clamp(0., 1.);
        // SAFETY: no event context is given.
        unsafe { endpoint.SetMasterVolumeLevelScalar(level, std::ptr::null()) }?;
        // SAFETY: as above.
        unsafe { endpoint.SetMute(volume.muted, std::ptr::null()) }
    });
    if let Err(err) = set {
        log::warn!("bar: setting the volume failed: {err}");
    }
}

fn screen_device() -> Option<HANDLE> {
    // SAFETY: a fixed device name; no access is asked beyond the control codes.
    unsafe {
        CreateFileW(
            w!(r"\\.\LCD"),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .ok()
}

/// The answer of the backlight query: which levels apply, then on mains and on battery.
fn brightness_levels(device: HANDLE) -> Option<[u8; 3]> {
    let mut levels = [0u8; 3];
    let mut got = 0;
    // SAFETY: the buffer's size goes with it.
    unsafe {
        DeviceIoControl(
            device,
            QUERY_BRIGHTNESS,
            None,
            0,
            Some(levels.as_mut_ptr().cast::<c_void>()),
            3,
            Some(&raw mut got),
            None,
        )
    }
    .ok()?;
    Some(levels)
}

fn brightness() -> Option<u8> {
    let device = screen_device()?;
    let levels = brightness_levels(device);
    // SAFETY: opened above.
    let _ = unsafe { CloseHandle(device) };
    let mains = crate::windows::dock::status().charging;
    levels.map(|[_, ac, dc]| if mains { ac } else { dc })
}

/// Sets the screen's backlight, in percent.
pub fn set_brightness(percent: u8) {
    let Some(device) = screen_device() else {
        return;
    };
    let level = percent.min(100);
    // Both mains and battery, so that it holds when the plug moves.
    let levels = [3u8, level, level];
    let mut got = 0;
    // SAFETY: the buffer's size goes with it.
    let set = unsafe {
        DeviceIoControl(
            device,
            SET_BRIGHTNESS,
            Some(levels.as_ptr().cast::<c_void>()),
            3,
            None,
            0,
            Some(&raw mut got),
            None,
        )
    };
    // SAFETY: opened above.
    let _ = unsafe { CloseHandle(device) };
    if let Err(err) = set {
        log::warn!("bar: setting the brightness failed: {err}");
    }
}

fn kind(wireless: Wireless) -> RadioKind {
    match wireless {
        Wireless::Wifi => RadioKind::WiFi,
        Wireless::Bluetooth => RadioKind::Bluetooth,
    }
}

fn radios() -> windows::core::Result<Vec<Radio>> {
    let all = Radio::GetRadiosAsync()?.join()?;
    Ok(all.into_iter().collect())
}

fn radio_on(radios: &[Radio], wireless: Wireless) -> Option<bool> {
    radios
        .iter()
        .find(|r| r.Kind().is_ok_and(|k| k == kind(wireless)))
        .and_then(|r| r.State().ok())
        .map(|state| state == RadioState::On)
}

/// Switches Wi-Fi or Bluetooth.
pub fn set_wireless(wireless: Wireless, on: bool) {
    let Ok(_com) = crate::windows::fileops::Com::init_waiting() else {
        return;
    };
    let state = if on { RadioState::On } else { RadioState::Off };
    let set = radios().and_then(|radios| {
        for radio in radios {
            if radio.Kind()? == kind(wireless) {
                radio.SetStateAsync(state)?.join()?;
            }
        }
        Ok(())
    });
    if let Err(err) = set {
        log::warn!("bar: switching a radio failed: {err}");
    }
}

/// The wireless service and its interfaces, for one look or one change.
struct Wlan {
    handle: HANDLE,
    interfaces: Vec<GUID>,
}

impl Wlan {
    fn open() -> Option<Self> {
        let mut version = 0;
        let mut handle = HANDLE::default();
        // SAFETY: valid out pointers.
        if unsafe { WlanOpenHandle(2, None, &raw mut version, &raw mut handle) } != 0 {
            return None;
        }
        let mut wlan = Self {
            handle,
            interfaces: Vec::new(),
        };
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: a live handle and a valid out pointer.
        if unsafe { WlanEnumInterfaces(handle, None, &raw mut list) } != 0 {
            return None;
        }
        // SAFETY: filled by the call above.
        let head = unsafe { &raw const (*list).InterfaceInfo };
        // SAFETY: as above.
        let count = unsafe { (*list).dwNumberOfItems } as usize;
        // SAFETY: the service filled `count` entries from `head` on.
        let entries = unsafe {
            std::slice::from_raw_parts(
                head.cast::<windows::Win32::NetworkManagement::WiFi::WLAN_INTERFACE_INFO>(),
                count,
            )
        };
        wlan.interfaces = entries.iter().map(|e| e.InterfaceGuid).collect();
        // SAFETY: allocated by the service for this caller.
        unsafe { WlanFreeMemory(list.cast()) };
        Some(wlan)
    }

    /// The networks of every interface, and whether Windows refused to say.
    fn networks(&self) -> (Vec<Network>, bool) {
        let mut found: Vec<Network> = Vec::new();
        let mut refused = false;
        for interface in &self.interfaces {
            let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
            // SAFETY: a live handle, a valid GUID and out pointer.
            let answer = unsafe {
                WlanGetAvailableNetworkList(self.handle, interface, 0, None, &raw mut list)
            };
            if answer != 0 {
                // ERROR_ACCESS_DENIED: the location permission.
                refused |= answer == 5;
                continue;
            }
            // SAFETY: filled by the call above.
            let head = unsafe { &raw const (*list).Network };
            // SAFETY: as above.
            let count = unsafe { (*list).dwNumberOfItems } as usize;
            // SAFETY: the service filled `count` entries from `head` on.
            let entries = unsafe {
                std::slice::from_raw_parts(
                    head.cast::<windows::Win32::NetworkManagement::WiFi::WLAN_AVAILABLE_NETWORK>(),
                    count,
                )
            };
            for entry in entries {
                let ssid = &entry.dot11Ssid;
                let len = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
                let name = String::from_utf8_lossy(&ssid.ucSSID[..len]).into_owned();
                if name.is_empty() {
                    continue;
                }
                let end = entry
                    .strProfileName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(0);
                let network = Network {
                    signal: entry.wlanSignalQuality,
                    secured: entry.bSecurityEnabled.as_bool(),
                    profile: String::from_utf16_lossy(&entry.strProfileName[..end]),
                    connected: entry.dwFlags & 1 != 0,
                    name,
                };
                // One line a name: the service lists a network once a band and once a profile.
                match found.iter_mut().find(|n| n.name == network.name) {
                    Some(old) => {
                        old.signal = old.signal.max(network.signal);
                        old.connected |= network.connected;
                        if old.profile.is_empty() {
                            old.profile = network.profile;
                        }
                    }
                    None => found.push(network),
                }
            }
            // SAFETY: allocated by the service for this caller.
            unsafe { WlanFreeMemory(list.cast()) };
        }
        found.sort_by_key(|n| (!n.connected, std::cmp::Reverse(n.signal)));
        (found, refused)
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        // SAFETY: opened in `open`.
        unsafe { WlanCloseHandle(self.handle, None) };
    }
}

/// Asks the wireless cards to look around again; the networks are read a moment later.
pub fn scan() {
    if let Some(wlan) = Wlan::open() {
        for interface in &wlan.interfaces {
            // SAFETY: a live handle and a valid GUID.
            unsafe { WlanScan(wlan.handle, interface, None, None, None) };
        }
    }
}

/// Joins a network this PC has a saved profile for.
pub fn join(profile: &str) {
    let Some(wlan) = Wlan::open() else {
        return;
    };
    let name = wide(profile);
    let parameters = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(name.as_ptr()),
        dot11BssType: dot11_BSS_type_infrastructure,
        ..Default::default()
    };
    for interface in &wlan.interfaces {
        // SAFETY: the profile's name outlives the call.
        let answer = unsafe { WlanConnect(wlan.handle, interface, &raw const parameters, None) };
        if answer != 0 {
            log::warn!("bar: joining a network failed ({answer})");
        }
    }
}

/// The card's whole state.
pub fn read() -> Quick {
    let Ok(_com) = crate::windows::fileops::Com::init_waiting() else {
        return Quick::default();
    };
    let radios = radios().unwrap_or_default();
    let (networks, networks_refused) = Wlan::open().map_or_default(|w| w.networks());
    Quick {
        volume: volume(),
        brightness: brightness(),
        wifi: radio_on(&radios, Wireless::Wifi),
        bluetooth: radio_on(&radios, Wireless::Bluetooth),
        networks,
        networks_refused,
        outputs: outputs(),
        devices: devices(),
        saver: saver(),
        captions: captions(),
        night_light: night_light(),
        hotspot: hotspot(),
        nearby: nearby(),
    }
}

/// `PKEY_Device_FriendlyName`.
static FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c_254e_df1c_4efd_8020_67d1_46a8_50e0),
    pid: 14,
};

/// The id of an audio device; its memory is COM's.
fn id_of(device: &IMMDevice) -> Option<String> {
    // SAFETY: a plain call.
    let id = unsafe { device.GetId() }.ok()?;
    // SAFETY: a NUL-terminated string from the call above.
    let text = unsafe { id.to_string() }.ok();
    // SAFETY: allocated for this caller.
    unsafe { CoTaskMemFree(Some(id.as_ptr().cast())) };
    text
}

fn name_of(device: &IMMDevice) -> Option<String> {
    // SAFETY: a plain call.
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
    // SAFETY: the key outlives the call.
    let value = unsafe { store.GetValue(std::ptr::from_ref(&FRIENDLY_NAME)) }.ok()?;
    Some(value.to_string()).filter(|name| !name.is_empty())
}

fn outputs() -> Vec<Output> {
    let listed = || -> windows::core::Result<Vec<Output>> {
        // SAFETY: COM is initialized by the caller; the enumerator is part of Windows.
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
        // SAFETY: a plain call.
        let current = unsafe { devices.GetDefaultAudioEndpoint(eRender, eMultimedia) }
            .ok()
            .and_then(|device| id_of(&device));
        // SAFETY: a plain call.
        let active = unsafe { devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }?;
        // SAFETY: a plain call.
        let count = unsafe { active.GetCount() }?;
        let mut found = Vec::new();
        for index in 0..count {
            // SAFETY: an index below the count.
            let device = unsafe { active.Item(index) }?;
            if let (Some(id), Some(name)) = (id_of(&device), name_of(&device)) {
                found.push(Output {
                    current: current.as_ref() == Some(&id),
                    id,
                    name,
                });
            }
        }
        Ok(found)
    };
    listed().unwrap_or_default()
}

/// A screen's color table: 256 steps each of red, green and blue.
type Ramp = [[u16; 256]; 3];

/// How much of each color the night light lets through.
const WARM: [f32; 3] = [1., 0.86, 0.68];

/// The table the screen had before the night light, to give it back.
static BEFORE_WARM: Mutex<Option<Ramp>> = Mutex::new(None);

fn ramp_scaled(by: [f32; 3]) -> Ramp {
    by.map(|share| std::array::from_fn(|step| (step as f32 * 257. * share) as u16))
}

fn with_screen<T>(act: impl FnOnce(HDC) -> T) -> T {
    // SAFETY: no window is the whole screen.
    let screen = unsafe { GetDC(None) };
    let answer = act(screen);
    // SAFETY: got above.
    unsafe { ReleaseDC(None, screen) };
    answer
}

fn ramp() -> Option<Ramp> {
    let mut ramp: Ramp = [[0; 256]; 3];
    let read = with_screen(|screen| {
        // SAFETY: the buffer is a whole table.
        unsafe { GetDeviceGammaRamp(screen, ramp.as_mut_ptr().cast()) }
    });
    read.as_bool().then_some(ramp)
}

fn set_ramp(ramp: &Ramp) -> bool {
    with_screen(|screen| {
        // SAFETY: the buffer is a whole table.
        unsafe { SetDeviceGammaRamp(screen, ramp.as_ptr().cast()) }
    })
    .as_bool()
}

/// Whether `ramp` is the night light's own.
fn is_warm(ramp: &Ramp) -> bool {
    let warm = ramp_scaled(WARM);
    // The top of green and blue say it; drivers round a little.
    [1, 2]
        .iter()
        .all(|&c| ramp[c][255].abs_diff(warm[c][255]) < 600)
}

/// Whether the night light is on.
pub fn night_light() -> Option<bool> {
    ramp().map(|ramp| is_warm(&ramp))
}

/// Warms the screen's colors, or gives back the ones it had.
pub fn set_night_light(on: bool) {
    let mut before = BEFORE_WARM.lock();
    let wanted = if on {
        if before.is_none() {
            *before = ramp().filter(|ramp| !is_warm(ramp));
        }
        ramp_scaled(WARM)
    } else {
        before.take().unwrap_or_else(|| ramp_scaled([1.; 3]))
    };
    if !set_ramp(&wanted) {
        log::warn!("bar: the screen did not take the color table");
    }
}

fn tethering() -> windows::core::Result<NetworkOperatorTetheringManager> {
    let profile = NetworkInformation::GetInternetConnectionProfile()?;
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)
}

fn hotspot() -> Option<bool> {
    let state = tethering().ok()?.TetheringOperationalState().ok()?;
    Some(state == TetheringOperationalState::On)
}

/// Starts or stops sharing this PC's connection.
pub fn set_hotspot(on: bool) {
    let Ok(_com) = crate::windows::fileops::Com::init_waiting() else {
        return;
    };
    let set = tethering().and_then(|manager| {
        let asked = if on {
            manager.StartTetheringAsync()?
        } else {
            manager.StopTetheringAsync()?
        };
        asked.join()?;
        Ok(())
    });
    if let Err(err) = set {
        log::warn!("bar: switching the hotspot failed: {err}");
    }
}

/// Whether Windows shares with nearby devices: read only, the choice is made in Settings.
fn nearby() -> bool {
    let mut policy = 0u32;
    let mut size = 4;
    // SAFETY: a DWORD value is asked for into a DWORD.
    let answer = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\CDP"),
            w!("NearShareChannelUserAuthzPolicy"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut policy).cast()),
            Some(&raw mut size),
        )
    };
    answer.is_ok() && policy != 0
}

mod policy {
    // The macro's own code.
    #![expect(
        clippy::transmute_ptr_to_ptr,
        reason = "written by windows_core::interface"
    )]

    use windows::Win32::Media::Audio::ERole;
    use windows::core::{HRESULT, PCWSTR};

    /// The interface Windows' own sound panel uses to choose the output. It isn't documented; its
    /// layout has been the same since Windows 7, and every output switcher relies on it.
    #[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub(super) unsafe trait IPolicyConfig: windows_core::IUnknown {
        // The ten methods before the one used: never called, they only hold their places.
        unsafe fn mix_format(&self) -> HRESULT;
        unsafe fn device_format(&self) -> HRESULT;
        unsafe fn reset_device_format(&self) -> HRESULT;
        unsafe fn set_device_format(&self) -> HRESULT;
        unsafe fn processing_period(&self) -> HRESULT;
        unsafe fn set_processing_period(&self) -> HRESULT;
        unsafe fn share_mode(&self) -> HRESULT;
        unsafe fn set_share_mode(&self) -> HRESULT;
        unsafe fn property_value(&self) -> HRESULT;
        unsafe fn set_property_value(&self) -> HRESULT;
        pub unsafe fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    }
}
use policy::IPolicyConfig;

const POLICY_CONFIG: GUID = GUID::from_u128(0x870a_f99c_171d_4f9e_af0d_e63d_f40c_2bc9);

/// Sends the sound to the output with this id.
pub fn set_output(id: &str) {
    let Ok(_com) = crate::windows::fileops::Com::init() else {
        return;
    };
    let id = wide(id);
    // SAFETY: COM is initialized; the class is part of Windows.
    let config: windows::core::Result<IPolicyConfig> =
        unsafe { CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL) };
    let set = config.and_then(|config| {
        for role in [eConsole, eMultimedia, eCommunications] {
            // SAFETY: the id outlives the call.
            unsafe { config.set_default_endpoint(PCWSTR(id.as_ptr()), role) }.ok()?;
        }
        Ok(())
    });
    if let Err(err) = set {
        log::warn!("bar: choosing the sound output failed: {err}");
    }
}

fn devices() -> Vec<Device> {
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: u32::try_from(size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>()).unwrap_or(0),
        fReturnAuthenticated: true.into(),
        fReturnRemembered: true.into(),
        fReturnConnected: true.into(),
        ..Default::default()
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: u32::try_from(size_of::<BLUETOOTH_DEVICE_INFO>()).unwrap_or(0),
        ..Default::default()
    };
    let mut found = Vec::new();
    // SAFETY: sized structs; no radio given is every radio. An error is "no devices".
    let Ok(search_handle) = (unsafe { BluetoothFindFirstDevice(&raw const search, &raw mut info) })
    else {
        return found;
    };
    loop {
        let end = info.szName.iter().position(|&c| c == 0).unwrap_or(0);
        if end > 0 {
            found.push(Device {
                name: String::from_utf16_lossy(&info.szName[..end]),
                connected: info.fConnected.as_bool(),
            });
        }
        // SAFETY: a live search and a sized struct.
        if unsafe { BluetoothFindNextDevice(search_handle, &raw mut info) }.is_err() {
            break;
        }
    }
    // SAFETY: opened above.
    let _ = unsafe { BluetoothFindDeviceClose(search_handle) };
    found.sort_by_key(|device| !device.connected);
    found
}

/// The overlay over the power plan that Settings calls "best power efficiency".
const EFFICIENCY: GUID = GUID::from_u128(0x961c_c777_2547_4f9d_8174_7d86_181b_8a7a);

/// The power mode's two functions, which `powrprof.dll` exports without a header.
fn power_mode(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    // SAFETY: a system library, by name, from System32 only.
    let library = unsafe { LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) };
    // SAFETY: a loaded library and a NUL-terminated name.
    unsafe { GetProcAddress(library.ok()?, name) }
}

fn saver() -> bool {
    let Some(get) = power_mode(s!("PowerGetEffectiveOverlayScheme")) else {
        return false;
    };
    // SAFETY: the function takes a GUID to fill and returns an error code.
    let get: unsafe extern "system" fn(*mut GUID) -> u32 = unsafe { std::mem::transmute(get) };
    let mut scheme = GUID::zeroed();
    // SAFETY: a valid out pointer.
    unsafe { get(&raw mut scheme) == 0 && scheme == EFFICIENCY }
}

/// Switches the power mode to "best power efficiency", or back to "balanced".
pub fn set_saver(on: bool) {
    let Some(set) = power_mode(s!("PowerSetActiveOverlayScheme")) else {
        return;
    };
    // SAFETY: the function takes a GUID by value and returns an error code.
    let set: unsafe extern "system" fn(GUID) -> u32 = unsafe { std::mem::transmute(set) };
    let scheme = if on { EFFICIENCY } else { GUID::zeroed() };
    // SAFETY: no pointers.
    let answer = unsafe { set(scheme) };
    if answer != 0 {
        log::warn!("bar: changing the power mode failed ({answer})");
    }
}

fn captions() -> bool {
    // SAFETY: a fixed class name.
    unsafe { FindWindowW(w!("LiveCaptionsDesktopWindow"), None) }.is_ok()
}
