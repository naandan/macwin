//! Screen brightness of laptops, through WMI (the only interface Windows has for it).

use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Wmi::*;

/// Milliseconds to wait for WMI's answer.
const WAIT: i32 = 5000;

/// COM must be initialised on this thread.
fn connect(namespace: &str) -> Result<IWbemServices> {
    unsafe {
        let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let none = BSTR::new();
        let svc = loc.ConnectServer(&BSTR::from(namespace), &none, &none, &none, WBEM_FLAG_CONNECT_USE_MAX_WAIT.0, &none, None)?;
        // 10: RPC_C_AUTHN_WINNT, 0: RPC_C_AUTHZ_NONE
        CoSetProxyBlanket(&svc, 10, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
        Ok(svc)
    }
}

/// One property of the first object of a class.
fn first(svc: &IWbemServices, class: &str, property: &str) -> Result<VARIANT> {
    unsafe {
        let q = BSTR::from(format!("SELECT * FROM {class}"));
        let rows = svc.ExecQuery(&BSTR::from("WQL"), &q, WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
        CoSetProxyBlanket(&rows, 10, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
        let (mut row, mut n) = ([None], 0);
        rows.Next(WAIT, &mut row, &mut n).ok()?;
        let row = row[0].take().ok_or_else(Error::empty)?;
        let mut v = VARIANT::default();
        row.Get(&HSTRING::from(property), 0, &mut v, None, None)?;
        Ok(v)
    }
}

/// Calls a method and returns its results. `path`: the object, or the class for static ones.
fn call(svc: &IWbemServices, class: &str, path: &BSTR, method: &str, args: &[(&str, VARIANT)]) -> Result<Option<IWbemClassObject>> {
    unsafe {
        let mut c = None;
        svc.GetObject(&BSTR::from(class), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut c), None)?;
        let c = c.ok_or_else(Error::empty)?;
        let (mut sig, mut out_sig) = (None, None);
        c.GetMethod(&HSTRING::from(method), 0, &mut sig, &mut out_sig)?;
        let input = sig.ok_or_else(Error::empty)?.SpawnInstance(0)?;
        for (name, v) in args {
            input.Put(&HSTRING::from(*name), 0, v, 0)?;
        }
        let mut out = None;
        svc.ExecMethod(path, &BSTR::from(method), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, &input, Some(&mut out), None)?;
        Ok(out)
    }
}

/// 0..1, None if the screen can't be asked (most desktop monitors).
pub fn brightness() -> Option<f32> {
    let v = first(&connect("ROOT\\WMI").ok()?, "WmiMonitorBrightness", "CurrentBrightness").ok()?;
    Some((u32::try_from(&v).ok()? as f32 / 100.0).clamp(0.0, 1.0))
}

pub fn set_brightness(v: f32) -> Result<()> {
    const CLASS: &str = "WmiMonitorBrightnessMethods";
    let svc = connect("ROOT\\WMI")?;
    let path = BSTR::try_from(&first(&svc, CLASS, "__PATH")?)?;
    let percent = (v.clamp(0.0, 1.0) * 100.0).round() as u8;
    // WMI takes its uint32 as a signed VARIANT.
    call(&svc, CLASS, &path, "WmiSetBrightness", &[("Timeout", VARIANT::from(1i32)), ("Brightness", VARIANT::from(percent))])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test machines have no screen to dim, so read and call something every Windows has.
    #[test]
    fn talks_to_wmi() {
        // Wine's WMI is only a sketch of the real one.
        if std::env::var("WINEPREFIX").is_ok() {
            return;
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let svc = connect("ROOT\\CIMV2").unwrap();
        let os = BSTR::try_from(&first(&svc, "Win32_OperatingSystem", "Caption").unwrap()).unwrap();
        assert!(os.to_string().contains("Windows"), "{os}");
        // Like the brightness method: a number and another argument, through its class.
        let svc = connect("ROOT\\DEFAULT").unwrap();
        let args = [
            ("hDefKey", VARIANT::from(0x8000_0002u32 as i32)),
            ("sSubKeyName", VARIANT::from("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")),
            ("sValueName", VARIANT::from("SystemRoot")),
        ];
        let out = call(&svc, "StdRegProv", &BSTR::from("StdRegProv"), "GetStringValue", &args).unwrap().unwrap();
        let mut v = VARIANT::default();
        unsafe { out.Get(w!("sValue"), 0, &mut v, None, None).unwrap() };
        assert!(BSTR::try_from(&v).unwrap().to_string().to_lowercase().contains("windows"));
        // Must not crash without a laptop screen.
        if let Some(b) = brightness() {
            assert!((0.0..=1.0).contains(&b));
        }
    }
}
