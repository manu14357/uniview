//! Phones and cameras on a cable. Windows gives their files as objects with numbers and not as paths, so each path is
//! gone through name by name, and what was found is remembered.

use std::collections::HashSet;

use serde::Serialize;

use crate::item::{Item, FOLDER, HIDDEN};

/// As the page shows it, beside the drives.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Phone {
    pub name: String,
    pub path: String,
    /// In bytes. 0 when it does not tell.
    pub total: u64,
    pub free: u64,
}

#[cfg(windows)]
pub use system::{all, place};

/// Only Windows has a way to them that programs can use.
#[cfg(not(windows))]
pub fn all() -> Result<Vec<Phone>, String> {
    Ok(Vec::new())
}

#[cfg(not(windows))]
pub fn place(_: &str) -> super::place::Answer<std::sync::Arc<dyn super::place::Place>> {
    Err(super::place::Trouble::words("Phones and cameras can only be opened on Windows."))
}

/// What a device says of one of its objects.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
struct About {
    id: String,
    name: String,
    is_folder: bool,
    is_hidden: bool,
    size: u64,
    modified: u64,
    created: u64,
}

/// Windows shows drives with letters a second time as devices.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn is_phone(device: &str) -> bool {
    !device.is_empty() && !device.to_ascii_lowercase().contains("wpdbusenum")
}

/// The files of a folder, each with its number. A device can have two of the same name, which no path could tell apart.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn items_of(found: Vec<About>) -> Vec<(String, Item)> {
    let mut taken = HashSet::new();
    let mut items = Vec::with_capacity(found.len());
    for about in found {
        let name: String = about.name.chars().map(|letter| if letter == '/' { '-' } else { letter }).filter(|letter| !letter.is_control()).collect();
        let name = if matches!(name.trim(), "" | "." | "..") { format!("Without a name {}", about.id) } else { name };
        let numbered = |number: u32| if about.is_folder { format!("{name} ({number})") } else { crate::archive::paths::numbered(&name, number) };
        let Some(name) = std::iter::once(name.clone()).chain((2..10_000).map(numbered)).find(|name| taken.insert(name.to_lowercase())) else { continue };
        let hidden = about.is_hidden || name.starts_with('.') || crate::folders::has_hidden_name(&name);
        let flags = if about.is_folder { FOLDER } else { 0 } | if hidden { HIDDEN } else { 0 };
        let size = if about.is_folder { 0 } else { about.size };
        items.push((about.id, Item { name, size, modified: about.modified, created: about.created, flags }));
    }
    items
}

/// Milliseconds since 1970 of a day as Windows counts it, from the end of 1899 on, and on the clock of the device.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn of_date(date: f64) -> Option<i64> {
    const FIRST: f64 = 25_569.0;
    (date.is_finite() && (1.0..3_000_000.0).contains(&date)).then(|| ((date - FIRST) * 86_400.0).round() as i64 * 1000)
}

#[cfg(windows)]
mod system {
    use std::collections::HashMap;
    use std::io::{self, ErrorKind, Read};
    use std::mem::ManuallyDrop;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use windows::core::{implement, Interface, Result as Outcome, GUID, HRESULT, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Devices::PortableDevices::*;
    use windows::Win32::Foundation::{E_ACCESSDENIED, GENERIC_READ, PROPERTYKEY};
    use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemAlloc, CoTaskMemFree, IStream, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STGC_DEFAULT,
    };
    use windows::Win32::System::Variant::{VT_DATE, VT_ERROR, VT_LPWSTR};

    use super::super::address::{Address, Root};
    use super::super::lists;
    use super::super::place::{Answer, Pieces, Place, Trouble};
    use super::{is_phone, items_of, of_date, About, Phone};
    use crate::item::{Item, FOLDER};

    /// So long a device may take for one thing. Some wake up first.
    const PATIENCE: Duration = Duration::from_secs(60);
    /// The list of devices does not wait for one that is busy.
    const QUICK: Duration = Duration::from_secs(3);
    /// The free room is not asked for more often.
    const ROOM: Duration = Duration::from_secs(30);
    /// So many objects at a time.
    const STEP: usize = 200;
    const LARGEST_PIECE: usize = 1 << 20;
    const SMALLEST_PIECE: usize = 1 << 16;

    const LOCKED: &str = "Nothing is to be seen there. Unlock the phone and choose “File transfer” on it, then look again.";
    const SILENT: &str = "The device does not answer. Unlock it, or unplug it and plug it in again.";
    const AWAY: &str = "The device is not connected any more.";

    // ── The thread for all devices ─────────────────────────────────────────

    type Errand = Box<dyn FnOnce(&mut Devices) + Send>;

    /// All of this happens on one thread, as what Windows gives for a device stays with the thread that asked.
    fn send(errand: Errand) -> Answer<()> {
        static WORKER: Mutex<Option<mpsc::Sender<Errand>>> = Mutex::new(None);
        let mut worker = WORKER.lock().unwrap_or_else(PoisonError::into_inner);
        let failed = || Trouble::words("The devices cannot be asked right now. Try again.");
        if worker.is_none() {
            let (give, given) = mpsc::channel::<Errand>();
            let work = move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let mut devices = Devices::default();
                given.into_iter().for_each(|errand| errand(&mut devices));
            };
            std::thread::Builder::new().name("phones".into()).spawn(work).map_err(|_| failed())?;
            *worker = Some(give);
        }
        worker.as_ref().and_then(|worker| worker.send(errand).ok()).ok_or_else(failed)
    }

    fn ask<T: Send + 'static>(patience: Duration, work: impl FnOnce(&mut Devices) -> Answer<T> + Send + 'static) -> Answer<T> {
        let (tell, told) = mpsc::channel();
        send(Box::new(move |devices| {
            let _ = tell.send(work(devices));
        }))?;
        told.recv_timeout(patience).unwrap_or_else(|_| Err(Trouble::words(SILENT)))
    }

    #[derive(Default)]
    struct Devices {
        open: HashMap<String, Device>,
        /// Files that are read or written right now, by their number.
        streams: HashMap<u64, IStream>,
        last: u64,
    }

    struct Device {
        content: IPortableDeviceContent,
        properties: IPortableDeviceProperties,
        /// The numbers of what was listed, by the small letters of its path.
        ids: HashMap<Vec<String>, String>,
        room: Option<((u64, u64), Instant)>,
    }

    fn trouble(error: windows::core::Error) -> Trouble {
        const NOT_CONNECTED: [u32; 4] = [0x8007_048F, 0x8007_001F, 0x8007_0015, 0x8007_0037];
        let code = error.code().0 as u32;
        Trouble::Words(match code {
            _ if error.code() == E_ACCESSDENIED => "The device does not allow that.".into(),
            _ if NOT_CONNECTED.contains(&code) => AWAY.into(),
            0x8007_0070 => "The device is full. Make some room on it and try again.".into(),
            0x8007_00AA => "The device is busy. Try again in a moment.".into(),
            _ => format!("The device says: {}", error.message().trim()),
        })
    }

    fn make<T: Interface>(kind: &GUID) -> Outcome<T> {
        unsafe { CoCreateInstance(kind, None, CLSCTX_INPROC_SERVER) }
    }

    /// Takes over a text that Windows made.
    fn text_of(text: PWSTR) -> String {
        if text.is_null() {
            return String::new();
        }
        let own = unsafe { String::from_utf16_lossy(text.as_wide()) };
        unsafe { CoTaskMemFree(Some(text.as_ptr().cast())) };
        own
    }

    /// A number of an object, in the form in which a list of them wants it.
    fn variant_of(id: &str) -> Option<PROPVARIANT> {
        let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
        let memory = unsafe { CoTaskMemAlloc(wide.len() * 2) }.cast::<u16>();
        if memory.is_null() {
            return None;
        }
        unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), memory, wide.len()) };
        // Windows frees the text together with it.
        let inner = PROPVARIANT_0_0 { vt: VT_LPWSTR, wReserved1: 0, wReserved2: 0, wReserved3: 0, Anonymous: PROPVARIANT_0_0_0 { pwszVal: PWSTR(memory) } };
        Some(PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: ManuallyDrop::new(inner) } })
    }

    fn variants_of<'a>(ids: impl IntoIterator<Item = &'a str>) -> Outcome<IPortableDevicePropVariantCollection> {
        let list: IPortableDevicePropVariantCollection = make(&PortableDevicePropVariantCollection)?;
        for variant in ids.into_iter().filter_map(variant_of) {
            unsafe { list.Add(&variant)? };
        }
        Ok(list)
    }

    fn keys_of(keys: &[PROPERTYKEY]) -> Outcome<IPortableDeviceKeyCollection> {
        let list: IPortableDeviceKeyCollection = make(&PortableDeviceKeyCollection)?;
        keys.iter().try_for_each(|key| unsafe { list.Add(key) })?;
        Ok(list)
    }

    const ASKED: [PROPERTYKEY; 9] = [
        WPD_OBJECT_ID,
        WPD_OBJECT_NAME,
        WPD_OBJECT_ORIGINAL_FILE_NAME,
        WPD_OBJECT_CONTENT_TYPE,
        WPD_OBJECT_SIZE,
        WPD_OBJECT_DATE_MODIFIED,
        WPD_OBJECT_DATE_CREATED,
        WPD_OBJECT_ISHIDDEN,
        WPD_FUNCTIONAL_OBJECT_CATEGORY,
    ];

    /// A moment in the time of this computer, which is what devices give.
    fn of_here(local: i64) -> u64 {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::Time::TzSpecificLocalTimeToSystemTime;
        let digits = lists::stamp(local.max(0) as u64);
        let number = |from: usize, to: usize| digits.get(from..to).and_then(|piece| piece.parse::<u16>().ok()).unwrap_or(0);
        let here = SYSTEMTIME { wYear: number(0, 4), wMonth: number(4, 6), wDayOfWeek: 0, wDay: number(6, 8), wHour: number(8, 10), wMinute: number(10, 12), wSecond: number(12, 14), wMilliseconds: 0 };
        let mut there = here;
        if unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &here, &mut there) } == 0 {
            return local.max(0) as u64;
        }
        let number = i64::from;
        let moment = lists::moment(number(there.wYear), number(there.wMonth), number(there.wDay), number(there.wHour), number(there.wMinute), number(there.wSecond));
        moment.map_or(0, |moment| moment.max(0) as u64)
    }

    /// `None` for what is no file and no storage, such as the settings of a phone.
    fn about_of(values: &IPortableDeviceValues) -> Option<About> {
        let text = |key: &PROPERTYKEY| unsafe { values.GetStringValue(key) }.map(text_of).ok().filter(|text| !text.is_empty());
        let date = |key: &PROPERTYKEY| {
            let value = unsafe { values.GetValue(key) }.ok()?;
            let day = (value.vt() == VT_DATE).then(|| unsafe { value.Anonymous.Anonymous.Anonymous.date })?;
            of_date(day).map(of_here)
        };
        let kind = unsafe { values.GetGuidValue(&WPD_OBJECT_CONTENT_TYPE) }.unwrap_or_default();
        let is_storage = kind == WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT;
        if is_storage && unsafe { values.GetGuidValue(&WPD_FUNCTIONAL_OBJECT_CATEGORY) }.ok() != Some(WPD_FUNCTIONAL_CATEGORY_STORAGE) {
            return None;
        }
        let (name, file_name) = (text(&WPD_OBJECT_NAME), text(&WPD_OBJECT_ORIGINAL_FILE_NAME));
        Some(About {
            id: text(&WPD_OBJECT_ID)?,
            // The name alone often has no ending.
            name: if is_storage { name.or(file_name) } else { file_name.or(name) }.unwrap_or_default(),
            is_folder: is_storage || kind == WPD_CONTENT_TYPE_FOLDER,
            is_hidden: unsafe { values.GetBoolValue(&WPD_OBJECT_ISHIDDEN) }.is_ok_and(|is_so| is_so.as_bool()),
            size: unsafe { values.GetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE) }.unwrap_or(0),
            modified: date(&WPD_OBJECT_DATE_MODIFIED).unwrap_or(0),
            created: date(&WPD_OBJECT_DATE_CREATED).unwrap_or(0),
        })
    }

    /// Hears what a device tells of many objects at once.
    #[implement(IPortableDevicePropertiesBulkCallback)]
    struct Heard {
        found: Arc<Mutex<Vec<About>>>,
        end: mpsc::Sender<()>,
    }

    impl IPortableDevicePropertiesBulkCallback_Impl for Heard_Impl {
        fn OnStart(&self, _: *const GUID) -> Outcome<()> {
            Ok(())
        }

        fn OnProgress(&self, _: *const GUID, results: windows::core::Ref<IPortableDeviceValuesCollection>) -> Outcome<()> {
            let results = results.ok()?;
            let mut count = 0u32;
            unsafe { results.GetCount(&raw mut count)? };
            let about: Vec<About> = (0..count).filter_map(|at| unsafe { results.GetAt(at) }.ok()).filter_map(|values| about_of(&values)).collect();
            self.found.lock().unwrap_or_else(PoisonError::into_inner).extend(about);
            Ok(())
        }

        fn OnEnd(&self, _: *const GUID, _: HRESULT) -> Outcome<()> {
            let _ = self.end.send(());
            Ok(())
        }
    }

    // ── One device ─────────────────────────────────────────────────────────

    fn small(pieces: &[String]) -> Vec<String> {
        pieces.iter().map(|piece| piece.to_lowercase()).collect()
    }

    fn values() -> Outcome<IPortableDeviceValues> {
        make(&PortableDeviceValues)
    }

    impl Device {
        fn open(id: &str) -> Outcome<Device> {
            /// Windows asks each program to say how far the device may act in its name.
            const IMPERSONATION: u32 = 0x0002_0000;
            let client = values()?;
            unsafe {
                client.SetStringValue(&WPD_CLIENT_NAME, windows::core::w!("UniView"))?;
                client.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 1)?;
                client.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 0)?;
                client.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0)?;
                client.SetUnsignedIntegerValue(&WPD_CLIENT_SECURITY_QUALITY_OF_SERVICE, IMPERSONATION)?;
            }
            let device: IPortableDevice = make(&PortableDeviceFTM)?;
            let name = HSTRING::from(id);
            if let Err(error) = unsafe { device.Open(&name, &client) } {
                if error.code() != E_ACCESSDENIED {
                    return Err(error);
                }
                // Some can only be read.
                unsafe {
                    client.SetUnsignedIntegerValue(&WPD_CLIENT_DESIRED_ACCESS, GENERIC_READ.0)?;
                    device.Open(&name, &client)?;
                }
            }
            let content = unsafe { device.Content()? };
            let properties = unsafe { content.Properties()? };
            Ok(Device { content, properties, ids: HashMap::new(), room: None })
        }

        fn children(&self, id: &str) -> Outcome<Vec<String>> {
            let list = unsafe { self.content.EnumObjects(0, &HSTRING::from(id), None::<&IPortableDeviceValues>)? };
            let mut ids = Vec::new();
            loop {
                let mut some = [PWSTR::null(); STEP];
                let mut count = 0;
                let result = unsafe { list.Next(&mut some, &mut count) };
                ids.extend(some.into_iter().take((count as usize).min(STEP)).map(text_of));
                result.ok()?;
                if count == 0 || result != HRESULT(0) {
                    return Ok(ids);
                }
            }
        }

        fn about(&self, id: &str) -> Outcome<Option<About>> {
            let values = unsafe { self.properties.GetValues(&HSTRING::from(id), &keys_of(&ASKED)?)? };
            Ok(about_of(&values).map(|about| About { id: id.to_string(), ..about }))
        }

        /// All that is known of many objects. Asked for together, which not every device can answer.
        fn together(&self, ids: &[String]) -> Outcome<Vec<About>> {
            let bulk: IPortableDevicePropertiesBulk = self.properties.cast()?;
            let found = Arc::new(Mutex::new(Vec::new()));
            let (end, ended) = mpsc::channel();
            let heard: IPortableDevicePropertiesBulkCallback = Heard { found: found.clone(), end }.into();
            for some in ids.chunks(STEP) {
                let context = unsafe { bulk.QueueGetValuesByObjectList(&variants_of(some.iter().map(String::as_str))?, &keys_of(&ASKED)?, &heard)? };
                unsafe { bulk.Start(&context)? };
                if ended.recv_timeout(PATIENCE / 3).is_err() {
                    let _ = unsafe { bulk.Cancel(&context) };
                    break;
                }
            }
            let found = std::mem::take(&mut *found.lock().unwrap_or_else(PoisonError::into_inner));
            Ok(found)
        }

        /// What is in an object, and remembers the numbers of it.
        fn list(&mut self, id: &str, path: &[String]) -> Outcome<Vec<Item>> {
            let ids = self.children(id)?;
            let mut known: HashMap<String, About> = HashMap::new();
            if ids.len() > 3 {
                known.extend(self.together(&ids).unwrap_or_default().into_iter().map(|about| (about.id.clone(), about)));
            }
            let is_told = !known.is_empty();
            let mut found = Vec::with_capacity(ids.len());
            for id in &ids {
                match known.remove(id) {
                    Some(about) => found.push(about),
                    // At the top there is also what is no storage.
                    None if is_told && path.is_empty() => {}
                    None => found.extend(self.about(id).ok().flatten()),
                }
            }
            if path.is_empty() {
                found.retain(|about| about.is_folder);
            }
            let own = small(path);
            self.ids.retain(|known, _| known.len() != own.len() + 1 || !known.starts_with(&own));
            let mut items = Vec::with_capacity(found.len());
            for (id, item) in items_of(found) {
                let mut path = own.clone();
                path.push(item.name.to_lowercase());
                self.ids.insert(path, id);
                items.push(item);
            }
            Ok(items)
        }

        /// The number of what has this path.
        fn id_of(&mut self, path: &[String]) -> Outcome<Option<String>> {
            if path.is_empty() {
                return Ok(Some(unsafe { WPD_DEVICE_OBJECT_ID.to_string() }.unwrap_or_else(|_| "DEVICE".into())));
            }
            let own = small(path);
            if let Some(id) = self.ids.get(&own) {
                return Ok(Some(id.clone()));
            }
            let folder = &path[..path.len() - 1];
            let Some(above) = self.id_of(folder)? else { return Ok(None) };
            self.list(&above, folder)?;
            Ok(self.ids.get(&own).cloned())
        }

        fn room(&mut self) -> (u64, u64) {
            if let Some((room, _)) = self.room.filter(|(_, since)| since.elapsed() < ROOM) {
                return room;
            }
            let storages = self.children("DEVICE").unwrap_or_default();
            let number = |values: &IPortableDeviceValues, key: &PROPERTYKEY| unsafe { values.GetUnsignedLargeIntegerValue(key) }.unwrap_or(0);
            let mut room = (0u64, 0u64);
            for id in storages {
                let values = keys_of(&[WPD_STORAGE_FREE_SPACE_IN_BYTES, WPD_STORAGE_CAPACITY]).and_then(|keys| unsafe { self.properties.GetValues(&HSTRING::from(id.as_str()), &keys) });
                if let Ok(values) = values {
                    room.0 = room.0.saturating_add(number(&values, &WPD_STORAGE_FREE_SPACE_IN_BYTES));
                    room.1 = room.1.saturating_add(number(&values, &WPD_STORAGE_CAPACITY));
                }
            }
            self.room = Some((room, Instant::now()));
            room
        }

        /// What every new object needs.
        fn new_values(&mut self, path: &[String]) -> Answer<IPortableDeviceValues> {
            let Some((name, folder)) = path.split_last().filter(|(_, folder)| !folder.is_empty()) else {
                return Err(Trouble::words("Nothing can be put there. Open a folder on the device first."));
            };
            let above = self.id_of(folder).map_err(trouble)?.ok_or_else(|| Trouble::words("The folder is not there any more."))?;
            let name = HSTRING::from(name.as_str());
            let fill = || -> Outcome<IPortableDeviceValues> {
                let values = values()?;
                unsafe {
                    values.SetStringValue(&WPD_OBJECT_PARENT_ID, &HSTRING::from(above.as_str()))?;
                    values.SetStringValue(&WPD_OBJECT_NAME, &name)?;
                    values.SetStringValue(&WPD_OBJECT_ORIGINAL_FILE_NAME, &name)?;
                }
                Ok(values)
            };
            fill().map_err(trouble)
        }

        fn remove(&mut self, path: &[String]) -> Answer<()> {
            let id = self.id_of(path).map_err(trouble)?.ok_or_else(|| Trouble::words("It is not there any more."))?;
            let mut results = None;
            unsafe { self.content.Delete(PORTABLE_DEVICE_DELETE_NO_RECURSION.0 as u32, &variants_of([id.as_str()]).map_err(trouble)?, &mut results) }.map_err(trouble)?;
            // It can say yes to the whole, and no to the one file.
            if let Some(results) = results {
                let value = PROPVARIANT::default();
                if unsafe { results.GetAt(0, &value) }.is_ok() && value.vt() == VT_ERROR {
                    HRESULT(unsafe { value.Anonymous.Anonymous.Anonymous.scode }).ok().map_err(trouble)?;
                }
            }
            self.ids.remove(&small(path));
            self.room = None;
            Ok(())
        }

        fn rename(&mut self, from: &[String], to: &[String]) -> Answer<()> {
            let (Some((_, folder)), Some((name, target))) = (from.split_last(), to.split_last()) else { return Err(Trouble::words("This cannot get another name.")) };
            if small(folder) != small(target) {
                return Err(Trouble::words("The device cannot move files by itself."));
            }
            let id = self.id_of(from).map_err(trouble)?.ok_or_else(|| Trouble::words("It is not there any more."))?;
            let new = HSTRING::from(name.as_str());
            let change = |key: &PROPERTYKEY| -> Outcome<()> {
                let values = values()?;
                unsafe { values.SetStringValue(key, &new)? };
                unsafe { self.properties.SetValues(&HSTRING::from(id.as_str()), &values) }.map(|_| ())
            };
            let result = change(&WPD_OBJECT_ORIGINAL_FILE_NAME).or_else(|_| change(&WPD_OBJECT_NAME));
            self.ids.remove(&small(from));
            // Devices say yes and do nothing.
            let now = self.about(&id).map_err(trouble)?;
            if now.is_some_and(|about| about.name == *name) {
                self.ids.insert(small(to), id);
                return Ok(());
            }
            Err(result.map_err(trouble).err().unwrap_or_else(|| Trouble::words("The device does not change names.")))
        }
    }

    impl Devices {
        fn device(&mut self, id: &str) -> Answer<&mut Device> {
            if !self.open.contains_key(id) {
                let device = Device::open(id).map_err(|_| Trouble::words(AWAY))?;
                self.open.insert(id.to_string(), device);
            }
            self.open.get_mut(id).ok_or_else(|| Trouble::words(AWAY))
        }

        /// Does something that changes nothing. If that fails, what was remembered may be too old, and it is tried once more.
        fn with<T>(&mut self, id: &str, work: impl Fn(&mut Device) -> Answer<T>) -> Answer<T> {
            let result = self.device(id).and_then(&work);
            if result.is_ok() {
                return result;
            }
            if self.streams.is_empty() {
                self.open.remove(id);
            } else if let Some(device) = self.open.get_mut(id) {
                // A file is copied right now, which needs the connection.
                device.ids.clear();
            }
            self.device(id).and_then(work)
        }

        fn keep(&mut self, stream: IStream) -> u64 {
            self.last += 1;
            self.streams.insert(self.last, stream);
            self.last
        }

        fn all(&mut self) -> Outcome<Vec<Phone>> {
            let manager: IPortableDeviceManager = make(&PortableDeviceManager)?;
            let mut count = 0;
            unsafe {
                manager.RefreshDeviceList()?;
                manager.GetDevices(std::ptr::null_mut(), &mut count)?;
            }
            let mut ids = vec![PWSTR::null(); count as usize];
            if count > 0 {
                unsafe { manager.GetDevices(ids.as_mut_ptr(), &mut count)? };
            }
            ids.truncate(count as usize);
            let ids: Vec<String> = ids.into_iter().map(text_of).filter(|id| is_phone(id)).collect();
            self.open.retain(|id, _| ids.contains(id));
            let phone = |id: String| {
                let name = name_of(&manager, &id);
                let (free, total) = self.device(&id).map(Device::room).unwrap_or_default();
                Phone { name, path: Address::of_root(Root::Phone(id)).to_string(), total, free }
            };
            Ok(ids.into_iter().map(phone).collect())
        }
    }

    fn name_of(manager: &IPortableDeviceManager, id: &str) -> String {
        let id = HSTRING::from(id);
        let read = |ask: &dyn Fn(PWSTR, *mut u32) -> Outcome<()>| {
            let mut buffer = [0u16; 256];
            let mut length = buffer.len() as u32;
            ask(PWSTR(buffer.as_mut_ptr()), &mut length).ok()?;
            let end = buffer.iter().position(|letter| *letter == 0).unwrap_or(buffer.len());
            Some(String::from_utf16_lossy(&buffer[..end]).trim().to_string()).filter(|name| !name.is_empty())
        };
        let friendly = || read(&|text, length| unsafe { manager.GetDeviceFriendlyName(PCWSTR(id.as_ptr()), text, length) });
        let described = || read(&|text, length| unsafe { manager.GetDeviceDescription(PCWSTR(id.as_ptr()), text, length) });
        friendly().or_else(described).unwrap_or_else(|| "Phone or camera".into())
    }

    /// The devices that are connected. While one is busy, those that were there the last time.
    pub fn all() -> Result<Vec<Phone>, String> {
        static KNOWN: Mutex<Vec<Phone>> = Mutex::new(Vec::new());
        static IS_ASKED: AtomicBool = AtomicBool::new(false);
        let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        if IS_ASKED.swap(true, Ordering::SeqCst) {
            return Ok(known().clone());
        }
        let found = ask(QUICK, move |devices| {
            // On some editions of Windows there is nothing that knows of devices.
            let found = devices.all().unwrap_or_default();
            known().clone_from(&found);
            IS_ASKED.store(false, Ordering::SeqCst);
            Ok(found)
        });
        Ok(found.unwrap_or_else(|_| known().clone()))
    }

    // ── As a place ─────────────────────────────────────────────────────────

    struct Handle {
        device: String,
    }

    pub fn place(device: &str) -> Answer<Arc<dyn Place>> {
        Ok(Arc::new(Handle { device: device.to_string() }))
    }

    impl Handle {
        fn with<T: Send + 'static>(&self, path: Pieces, work: impl Fn(&mut Device, &[String]) -> Answer<T> + Send + 'static) -> Answer<T> {
            let (device, path) = (self.device.clone(), path.to_vec());
            ask(PATIENCE, move |devices| devices.with(&device, |device| work(device, &path)))
        }

        /// Never twice: the second time it could be about another file.
        fn change(&self, path: Pieces, work: impl FnOnce(&mut Device, &[String]) -> Answer<()> + Send + 'static) -> Answer<()> {
            let (device, path) = (self.device.clone(), path.to_vec());
            ask(PATIENCE, move |devices| devices.device(&device).and_then(|device| work(device, &path)))
        }
    }

    /// A file of a device on its way here.
    struct Reading {
        id: u64,
        step: usize,
        piece: Vec<u8>,
        at: usize,
    }

    impl Read for Reading {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.at >= self.piece.len() {
                let (id, step) = (self.id, self.step);
                self.piece = ask(PATIENCE, move |devices| {
                    let stream = devices.streams.get(&id).ok_or_else(|| Trouble::words(AWAY))?;
                    let mut piece = vec![0u8; step];
                    let mut count = 0;
                    unsafe { stream.Read(piece.as_mut_ptr().cast(), step as u32, Some(&mut count)) }.ok().map_err(trouble)?;
                    piece.truncate(count as usize);
                    Ok(piece)
                })
                .map_err(|trouble| io::Error::other(trouble.to_string()))?;
                self.at = 0;
            }
            let count = buffer.len().min(self.piece.len() - self.at);
            buffer[..count].copy_from_slice(&self.piece[self.at..self.at + count]);
            self.at += count;
            Ok(count)
        }
    }

    impl Drop for Reading {
        fn drop(&mut self) {
            let id = self.id;
            let _ = send(Box::new(move |devices| drop(devices.streams.remove(&id))));
        }
    }

    fn step_of(best: u32) -> usize {
        (best as usize).clamp(SMALLEST_PIECE, LARGEST_PIECE)
    }

    impl Handle {
        fn begin(&self, file: Pieces, size: u64) -> Answer<(u64, usize)> {
            let (device, path) = (self.device.clone(), file.to_vec());
            ask(PATIENCE, move |devices| {
                let device = devices.device(&device)?;
                let values = device.new_values(&path)?;
                let (mut stream, mut best) = (None, 0);
                unsafe {
                    values.SetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE, size).map_err(trouble)?;
                    values.SetGuidValue(&WPD_OBJECT_CONTENT_TYPE, &WPD_CONTENT_TYPE_GENERIC_FILE).map_err(trouble)?;
                    values.SetGuidValue(&WPD_OBJECT_FORMAT, &WPD_OBJECT_FORMAT_UNSPECIFIED).map_err(trouble)?;
                    device.content.CreateObjectWithPropertiesAndData(&values, &mut stream, &mut best, std::ptr::null_mut()).map_err(trouble)?;
                }
                let stream = stream.ok_or_else(|| Trouble::words("The device does not take files."))?;
                Ok((devices.keep(stream), step_of(best)))
            })
        }

        fn write_piece(id: u64, piece: Vec<u8>) -> Answer<()> {
            ask(PATIENCE, move |devices| {
                let stream = devices.streams.get(&id).ok_or_else(|| Trouble::words(AWAY))?;
                let mut done = 0;
                while done < piece.len() {
                    let mut count = 0;
                    unsafe { stream.Write(piece[done..].as_ptr().cast(), (piece.len() - done) as u32, Some(&mut count)) }.ok().map_err(trouble)?;
                    if count == 0 {
                        return Err(Trouble::words("The device took no more of the file. Is it full?"));
                    }
                    done += count as usize;
                }
                Ok(())
            })
        }

        /// Only after this the file is there.
        fn commit(&self, file: Pieces, id: u64) -> Answer<()> {
            let (device, path) = (self.device.clone(), file.to_vec());
            ask(PATIENCE, move |devices| {
                let stream = devices.streams.remove(&id).ok_or_else(|| Trouble::words(AWAY))?;
                unsafe { stream.Commit(STGC_DEFAULT) }.map_err(trouble)?;
                let made = stream.cast::<IPortableDeviceDataStream>().and_then(|stream| unsafe { stream.GetObjectID() }).map(text_of);
                if let (Ok(made), Ok(device)) = (made, devices.device(&device)) {
                    device.ids.insert(small(&path), made);
                    device.room = None;
                }
                Ok(())
            })
        }

        fn gives_up(id: u64) {
            let _ = send(Box::new(move |devices| {
                if let Some(stream) = devices.streams.remove(&id) {
                    if let Ok(stream) = stream.cast::<IPortableDeviceDataStream>() {
                        let _ = unsafe { stream.Cancel() };
                    }
                }
            }));
        }
    }

    impl Place for Handle {
        fn list(&self, folder: Pieces) -> Answer<Vec<Item>> {
            self.with(folder, |device, path| {
                let id = device.id_of(path).map_err(trouble)?.ok_or_else(|| Trouble::words("The folder is not there any more."))?;
                let items = device.list(&id, path).map_err(trouble)?;
                if items.is_empty() && path.is_empty() {
                    return Err(Trouble::words(LOCKED));
                }
                Ok(items)
            })
        }

        fn about(&self, path: Pieces) -> Answer<Option<Item>> {
            self.with(path, |device, path| {
                let Some(id) = device.id_of(path).map_err(trouble)? else { return Ok(None) };
                let Some(name) = path.last() else { return Ok(Some(Item { flags: FOLDER, ..Item::default() })) };
                // What was remembered can be gone by now: then this fails, and is done once more without it.
                let about = device.about(&id).map_err(trouble)?;
                Ok(about.and_then(|about| items_of(vec![about]).pop()).map(|(_, item)| Item { name: name.clone(), ..item }))
            })
        }

        fn seems_taken(&self, path: Pieces) -> bool {
            matches!(self.about(path), Ok(Some(_)))
        }

        fn read(&self, file: Pieces, from: u64) -> Answer<Box<dyn Read + Send>> {
            if from > 0 {
                return Err(Trouble::CannotGoOn);
            }
            let (device, path) = (self.device.clone(), file.to_vec());
            let (id, step) = ask(PATIENCE, move |devices| {
                let (stream, step) = devices.with(&device, |device| {
                    let id = device.id_of(&path).map_err(trouble)?.ok_or_else(|| Trouble::words("The file is not there any more."))?;
                    let (mut stream, mut best) = (None, 0);
                    let resources = unsafe { device.content.Transfer() }.map_err(trouble)?;
                    // 0 is for reading.
                    unsafe { resources.GetStream(&HSTRING::from(id.as_str()), &WPD_RESOURCE_DEFAULT, 0, &mut best, &mut stream) }.map_err(trouble)?;
                    stream.map(|stream| (stream, step_of(best))).ok_or_else(|| Trouble::words("The device does not give this file."))
                })?;
                Ok((devices.keep(stream), step))
            })?;
            Ok(Box::new(Reading { id, step, piece: Vec::new(), at: 0 }))
        }

        fn write(&self, file: Pieces, content: &mut dyn Read, size: u64, from: u64) -> Answer<()> {
            if from > 0 {
                return Err(Trouble::CannotGoOn);
            }
            let (id, step) = self.begin(file, size)?;
            loop {
                let mut piece = vec![0; step];
                let mut filled = 0;
                while filled < step {
                    match content.read(&mut piece[filled..]) {
                        Ok(0) => break,
                        Ok(count) => filled += count,
                        Err(error) if error.kind() == ErrorKind::Interrupted => {}
                        Err(error) => {
                            Handle::gives_up(id);
                            return Err(Trouble::Words(error.to_string()));
                        }
                    }
                }
                piece.truncate(filled);
                if piece.is_empty() {
                    return self.commit(file, id);
                }
                if let Err(trouble) = Handle::write_piece(id, piece) {
                    Handle::gives_up(id);
                    return Err(trouble);
                }
            }
        }

        fn make_folder(&self, path: Pieces) -> Answer<()> {
            self.change(path, |device, path| {
                let values = device.new_values(path)?;
                let mut id = PWSTR::null();
                unsafe {
                    values.SetGuidValue(&WPD_OBJECT_CONTENT_TYPE, &WPD_CONTENT_TYPE_FOLDER).map_err(trouble)?;
                    device.content.CreateObjectWithPropertiesOnly(&values, &mut id).map_err(trouble)?;
                }
                device.ids.insert(small(path), text_of(id));
                Ok(())
            })
        }

        fn rename(&self, from: Pieces, to: Pieces) -> Answer<()> {
            let to = to.to_vec();
            self.change(from, move |device, from| device.rename(from, &to))
        }

        fn remove_file(&self, path: Pieces) -> Answer<()> {
            self.change(path, Device::remove)
        }

        fn remove_folder(&self, path: Pieces) -> Answer<()> {
            self.change(path, Device::remove)
        }

        fn free(&self) -> Option<(u64, u64)> {
            self.with(&[], |device, _| Ok(device.room())).ok().filter(|(_, total)| *total > 0)
        }
    }

    /// Only with what Windows has in memory for it. No device is asked.
    #[cfg(test)]
    mod tests {
        use super::*;

        fn date_of(day: f64) -> PROPVARIANT {
            let inner = PROPVARIANT_0_0 { vt: VT_DATE, wReserved1: 0, wReserved2: 0, wReserved3: 0, Anonymous: PROPVARIANT_0_0_0 { date: day } };
            PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: ManuallyDrop::new(inner) } }
        }

        #[test]
        fn understands_what_a_device_tells() {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            // Some editions of Windows know nothing of devices.
            let Ok(told) = values() else { return };
            unsafe {
                told.SetStringValue(&WPD_OBJECT_ID, windows::core::w!("o7")).unwrap();
                told.SetStringValue(&WPD_OBJECT_NAME, windows::core::w!("IMG_7")).unwrap();
                told.SetStringValue(&WPD_OBJECT_ORIGINAL_FILE_NAME, windows::core::w!("IMG_7 ä.jpg")).unwrap();
                told.SetGuidValue(&WPD_OBJECT_CONTENT_TYPE, &WPD_CONTENT_TYPE_IMAGE).unwrap();
                told.SetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE, 5_000_000_000).unwrap();
                told.SetValue(&WPD_OBJECT_DATE_MODIFIED, &date_of(46_024.5)).unwrap();
                told.SetBoolValue(&WPD_OBJECT_ISHIDDEN, true).unwrap();
            }
            let about = about_of(&told).unwrap();
            assert_eq!((about.id.as_str(), about.name.as_str(), about.size), ("o7", "IMG_7 ä.jpg", 5_000_000_000));
            assert!(about.is_hidden && !about.is_folder && about.created == 0);
            // No place is further than a day from the time of the world.
            assert!(about.modified.abs_diff(1_767_355_200_000) <= 86_400_000);
            unsafe {
                told.SetGuidValue(&WPD_OBJECT_CONTENT_TYPE, &WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT).unwrap();
                assert_eq!(about_of(&told), None);
                told.SetGuidValue(&WPD_FUNCTIONAL_OBJECT_CATEGORY, &WPD_FUNCTIONAL_CATEGORY_STORAGE).unwrap();
            }
            let storage = about_of(&told).unwrap();
            assert!(storage.is_folder && storage.name == "IMG_7");
        }

        #[test]
        fn hands_over_numbers_of_files() {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let Ok(list) = variants_of(["o1", "ö2"]) else { return };
            let (count, value) = (0u32, PROPVARIANT::default());
            unsafe {
                list.GetCount(&count).unwrap();
                list.GetAt(1, &value).unwrap();
            }
            assert_eq!((std::hint::black_box(count), value.to_string().as_str()), (2, "ö2"));
            assert!(keys_of(&ASKED).is_ok());
        }

        #[test]
        fn has_an_entry_for_each_call_of_a_device() {
            // So that a device that hangs is told of, and does not hold up the window.
            assert_eq!(ask(Duration::from_secs(5), |_| Ok(7)), Ok(7));
            assert_eq!(ask(Duration::from_millis(20), |_| { std::thread::sleep(Duration::from_millis(200)); Ok(7) }), Err(Trouble::words(SILENT)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(name: &str, is_folder: bool) -> About {
        About { id: format!("o{name}"), name: name.into(), is_folder, size: 5, ..About::default() }
    }

    #[test]
    fn leaves_out_drives_with_a_letter() {
        assert!(is_phone(r"\\?\usb#vid_04e8&pid_6860&ms_comp_mtp#6&1#{6ac27878-a6fa-4155-ba85-f98f491d4f33}"));
        assert!(!is_phone(r"\\?\SWD#WPDBUSENUM#_??_USBSTOR#DISK&VEN_X#{6ac27878}") && !is_phone(""));
    }

    #[test]
    fn gives_each_file_a_path_of_its_own() {
        let found = vec![about("IMG_1.jpg", false), about("img_1.JPG", false), about("a", true), about("A", true), about("SD/MMC", true), about("", false), about(".thumbs", true)];
        let items = items_of(found);
        let seen: Vec<_> = items.iter().map(|(_, item)| (item.name.as_str(), item.size, item.flags)).collect();
        assert_eq!(
            seen,
            [
                ("IMG_1.jpg", 5, 0),
                ("img_1 (2).JPG", 5, 0),
                ("a", 0, FOLDER),
                ("A (2)", 0, FOLDER),
                ("SD-MMC", 0, FOLDER),
                ("Without a name o", 5, 0),
                (".thumbs", 0, FOLDER | HIDDEN)
            ]
        );
        assert_eq!(items[1].0, "oimg_1.JPG");
    }

    #[test]
    fn reads_days_of_windows() {
        assert_eq!(of_date(25_569.0), Some(0));
        assert_eq!(of_date(46_024.5), Some(1_767_355_200_000));
        for bad in [0.0, -5.0, f64::NAN, f64::INFINITY, 1e12] {
            assert_eq!(of_date(bad), None);
        }
    }
}
