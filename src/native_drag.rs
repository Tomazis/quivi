//! Windows shell drag source. Explorer drops are cancelled before the shell
//! transfers anything. The viewer then asks which operation to perform.
use std::{
    cell::Cell,
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    rc::Rc,
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Storage::FileSystem::{MoveFileExW, MOVEFILE_COPY_ALLOWED},
        System::{Com::*, Ole::*, SystemServices::*, Variant::*},
        UI::{Accessibility::*, Shell::*, WindowsAndMessaging::*},
    },
};
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .map(|character| {
            if character == b'/' as u16 {
                b'\\' as u16
            } else {
                character
            }
        })
        .chain([0])
        .collect()
}
fn shell_target() -> Option<(HWND, POINT, bool)> {
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        let root = GetAncestor(WindowFromPoint(pt), GA_ROOT);
        let mut buf = [0; 64];
        let length = GetClassNameW(root, &mut buf);
        match String::from_utf16_lossy(&buf[..length as usize]).as_str() {
            "CabinetWClass" | "ExploreWClass" => Some((root, pt, false)),
            "Progman" | "WorkerW" => Some((root, pt, true)),
            _ => None,
        }
    }
}
#[implement(IDropSource)]
struct Source {
    folder: Rc<Cell<Option<(HWND, POINT, bool)>>>,
}
impl IDropSource_Impl for Source {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if (keys & MK_LBUTTON) != MODIFIERKEYS_FLAGS(0) {
            return S_OK;
        }
        if let Some(target) = shell_target() {
            self.folder.set(Some(target));
            return DRAGDROP_S_CANCEL;
        }
        DRAGDROP_S_DROP
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}
unsafe fn folder_for_tab(tab: IDispatch, root: HWND) -> Result<PathBuf> {
    if tab.cast::<IWebBrowserApp>()?.HWND()?.0 != root.0 {
        return Err(E_FAIL.into());
    }
    let browser: IShellBrowser = tab
        .cast::<IServiceProvider>()?
        .QueryService(&SID_STopLevelBrowser)?;
    let view = browser.QueryActiveShellView()?;
    if !IsWindowVisible(view.GetWindow()?).as_bool() {
        return Err(E_FAIL.into());
    }
    let folder: IPersistFolder2 = view.cast::<IFolderView>()?.GetFolder()?;
    let id = folder.GetCurFolder()?;
    let mut buf = vec![0u16; 32768];
    let ok = SHGetPathFromIDListEx(id, &mut buf, GPFIDL_FLAGS(0));
    CoTaskMemFree(Some(id.cast()));
    if !ok.as_bool() {
        return Err(E_FAIL.into());
    }
    let length = buf.iter().position(|unit| *unit == 0).unwrap_or(buf.len());
    Ok(OsString::from_wide(&buf[..length]).into())
}
unsafe fn explorer_path(root: HWND) -> Result<PathBuf> {
    let tabs: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
    for tab_index in 0..tabs.Count()? {
        let mut index = VARIANT::default();
        let variant = &mut *index.Anonymous.Anonymous;
        variant.vt = VT_I4;
        variant.Anonymous.lVal = tab_index;
        if let Ok(path) = tabs.Item(index).and_then(|tab| folder_for_tab(tab, root)) {
            return Ok(path);
        }
    }
    Err(E_FAIL.into())
}
unsafe fn destination(root: HWND, pt: POINT, desktop: bool) -> Result<PathBuf> {
    let mut dir = if desktop {
        let value = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
        let path = PathBuf::from(OsString::from_wide(value.as_wide()));
        CoTaskMemFree(Some(value.0.cast()));
        path
    } else {
        explorer_path(root)?
    };
    if let Ok(auto) =
        CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    {
        if let Ok(item) = auto.ElementFromPoint(pt) {
            if item.CurrentControlType().ok() == Some(UIA_ListItemControlTypeId) {
                if let Ok(name) = item.CurrentName() {
                    let name = name.to_string();
                    if Path::new(&name).file_name() == Some(name.as_ref())
                        && dir.join(&name).is_dir()
                    {
                        dir.push(name)
                    }
                }
            }
        }
    }
    Ok(dir)
}
struct Ole;
impl Drop for Ole {
    fn drop(&mut self) {
        unsafe { OleUninitialize() }
    }
}
unsafe fn shell_data(path: &Path) -> Result<IDataObject> {
    let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide(path).as_ptr()), None)?;
    let array: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
    array.BindToHandler(None, &BHID_DataObject)
}
pub fn start(path: &Path) -> super::Result<Option<PathBuf>> {
    std::fs::metadata(path)?;
    unsafe {
        OleInitialize(None)?;
        let _ole = Ole;
        let data = shell_data(path)?;
        let folder = Rc::new(Cell::new(None));
        let source: IDropSource = Source {
            folder: folder.clone(),
        }
        .into();
        let mut effect = DROPEFFECT::default();
        DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect).ok()?;
        match folder.take() {
            Some((root, pt, desktop)) => {
                Ok(Some(destination(root, pt, desktop).map_err(|_| {
                    "Cannot identify the destination. Drop onto an open folder in Explorer."
                })?))
            }
            None => Ok(None),
        }
    }
}
#[test]
fn shell_file_format() -> super::Result<()> {
    unsafe {
        OleInitialize(None)?;
        let _ole = Ole;
        let data = shell_data(&std::env::current_dir()?.join("tests/python.png"))?;
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
            ..Default::default()
        };
        data.QueryGetData(&format).ok()?;
        let mut medium = data.GetData(&format)?;
        ReleaseStgMedium(&mut medium);
    }
    Ok(())
}
#[test]
#[ignore = "requires an open Explorer window and its expected directory"]
fn explorer_destination() -> super::Result<()> {
    unsafe {
        OleInitialize(None)?;
        let _ole = Ole;
        let root = HWND(std::env::var("QUIVI_TEST_HWND")?.parse()?);
        assert_eq!(
            explorer_path(root)?,
            PathBuf::from(std::env::var_os("QUIVI_TEST_DIR").unwrap())
        );
    }
    Ok(())
}
pub fn move_file(from: &Path, to: &Path) -> Result<()> {
    unsafe {
        MoveFileExW(
            PCWSTR(wide(from).as_ptr()),
            PCWSTR(wide(to).as_ptr()),
            MOVEFILE_COPY_ALLOWED,
        )
    }
}
