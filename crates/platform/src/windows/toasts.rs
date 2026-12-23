//! What the bar's notifications card reads: the notifications Windows holds, through its own
//! listener, and the calendar's names in the user's language. Background thread.

use windows::Foundation::DateTime;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK, LOCALE_SMONTHNAME1, LOCALE_SSHORTESTDAYNAME1,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::core::PCWSTR;

/// A notification Windows is holding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    /// By which it is dismissed.
    pub id: u32,
    /// The name of the program that sent it.
    pub app: String,
    /// The program's AppUserModelID, to open it by.
    pub aumid: String,
    /// Its first line.
    pub title: String,
    /// The rest.
    pub body: String,
    /// When it arrived, local time: hour, minute, day, month.
    pub when: (u16, u16, u16, u16),
}

/// When Windows' store of notifications was last written: unchanged, so is the list. Listing
/// them costs some 50 ms of processor time, this two reads of a file's time.
#[must_use]
pub fn stamp() -> Option<std::time::SystemTime> {
    let folder = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join(r"Microsoft\Windows\Notifications");
    ["wpndatabase.db", "wpndatabase.db-wal"]
        .into_iter()
        .filter_map(|name| std::fs::metadata(folder.join(name)).ok()?.modified().ok())
        .max()
}

/// The notifications, newest first; `None` when Windows doesn't let them be read.
pub fn list() -> Option<Vec<Toast>> {
    let _com = crate::windows::fileops::Com::init_waiting().ok()?;
    let listener = UserNotificationListener::Current().ok()?;
    if listener.GetAccessStatus().ok()? != UserNotificationListenerAccessStatus::Allowed {
        return None;
    }
    let all = listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .ok()?
        .join()
        .ok()?;
    let mut found: Vec<(i64, Toast)> = all.into_iter().filter_map(|n| read(&n).ok()).collect();
    found.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
    Some(found.into_iter().map(|(_, toast)| toast).collect())
}

fn read(notification: &UserNotification) -> windows::core::Result<(i64, Toast)> {
    let when = notification.CreationTime()?;
    // Some senders have no app information; their notification is still shown.
    let info = notification.AppInfo().ok();
    let app = info
        .as_ref()
        .and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok())
        .map_or_default(|n| n.to_string_lossy());
    let aumid = info
        .as_ref()
        .and_then(|i| i.AppUserModelId().ok())
        .map_or_default(|n| n.to_string_lossy());
    let mut lines = Vec::new();
    if let Ok(binding) = notification
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)
    {
        for text in binding.GetTextElements()? {
            lines.push(text.Text()?.to_string_lossy());
        }
    }
    let mut lines = lines.into_iter();
    let title = lines.next().unwrap_or_default();
    let body = lines.collect::<Vec<_>>().join(" ");
    Ok((
        when.UniversalTime,
        Toast {
            id: notification.Id()?,
            app,
            aumid,
            title,
            body,
            when: local(when),
        },
    ))
}

fn local(when: DateTime) -> (u16, u16, u16, u16) {
    let ticks = u64::try_from(when.UniversalTime).unwrap_or(0);
    let file = FILETIME {
        dwLowDateTime: (ticks & 0xffff_ffff) as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut here = SYSTEMTIME::default();
    // SAFETY: valid in and out structs.
    if unsafe { FileTimeToSystemTime(&raw const file, &raw mut utc) }.is_err() {
        return (0, 0, 0, 0);
    }
    // SAFETY: as above; no time zone given is the current one.
    if unsafe { SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut here) }.is_err() {
        here = utc;
    }
    (here.wHour, here.wMinute, here.wDay, here.wMonth)
}

fn change(act: impl FnOnce(&UserNotificationListener) -> windows::core::Result<()>) {
    let Ok(_com) = crate::windows::fileops::Com::init_waiting() else {
        return;
    };
    if let Err(err) = UserNotificationListener::Current().and_then(|listener| act(&listener)) {
        log::warn!("bar: changing the notifications failed: {err}");
    }
}

/// Dismisses one notification.
pub fn dismiss(id: u32) {
    change(|listener| listener.RemoveNotification(id));
}

/// Dismisses them all.
pub fn clear() {
    change(UserNotificationListener::ClearNotifications);
}

fn locale_text(what: u32) -> String {
    let mut text = [0u16; 64];
    // SAFETY: a null name is the user's locale; the buffer's length goes with it.
    let len = unsafe { GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut text)) };
    let len = usize::try_from(len).unwrap_or(0).saturating_sub(1);
    String::from_utf16_lossy(&text[..len])
}

/// The name of the month, 1 to 12.
pub fn month_name(month: u16) -> String {
    let index = u32::from(month.clamp(1, 12)) - 1;
    locale_text(LOCALE_SMONTHNAME1 + index)
}

/// The first day of the week (0 is Monday) and the shortest names of the seven days from
/// Monday.
pub fn week() -> (u32, [String; 7]) {
    let first = locale_text(LOCALE_IFIRSTDAYOFWEEK).parse().unwrap_or(0);
    let names = std::array::from_fn(|day| locale_text(LOCALE_SSHORTESTDAYNAME1 + day as u32));
    (first, names)
}
