#![allow(unused_imports)]
#[allow(unused_imports)]
use super::*;

pub fn recognize(path: &Path) -> anyhow::Result<String> {
    let _pool = AutoreleasePool::new()?;
    unsafe { recognize_in_pool(path) }
}

pub(super) unsafe fn recognize_in_pool(path: &Path) -> anyhow::Result<String> {
    unsafe {
        let path_text = path.to_string_lossy();
        let path_c = CString::new(path_text.as_ref()).context("image path contains a nul byte")?;
        let ns_path =
            ns_string(path_c.as_c_str()).context("failed to build an image path string")?;
        let url = msg1(class(c"NSURL")?, sel(c"fileURLWithPath:"), ns_path);
        if url.is_null() {
            anyhow::bail!("failed to build a file URL for {}", path.display());
        }
        let request = Retained::new(msg0(
            msg0(class(c"VNRecognizeTextRequest")?, sel(c"alloc")),
            sel(c"init"),
        ));
        if request.get().is_null() {
            anyhow::bail!("failed to create VNRecognizeTextRequest");
        }
        msg_usize(request.get(), sel(c"setRevision:"), 3);
        msg_isize(request.get(), sel(c"setRecognitionLevel:"), 0);
        msg_bool_arg(
            request.get(),
            sel(c"setUsesLanguageCorrection:"),
            objc_yes(),
        );
        let languages = recognition_languages();
        if languages.is_null() {
            anyhow::bail!("failed to build Vision recognition languages");
        }
        msg1_void(request.get(), sel(c"setRecognitionLanguages:"), languages);
        let auto = sel(c"setAutomaticallyDetectsLanguage:");
        if msg_bool(request.get(), sel(c"respondsToSelector:"), auto) {
            msg_bool_arg(request.get(), auto, objc_yes());
        }
        let options = msg0(class(c"NSDictionary")?, sel(c"dictionary"));
        let handler = Retained::new(msg2(
            msg0(class(c"VNImageRequestHandler")?, sel(c"alloc")),
            sel(c"initWithURL:options:"),
            url,
            options,
        ));
        if handler.get().is_null() {
            anyhow::bail!("failed to create VNImageRequestHandler");
        }
        let requests =
            ns_array(&[request.get()]).context("failed to build the Vision request array")?;
        let mut error = std::ptr::null_mut();
        let ok = msg_perform(
            handler.get(),
            sel(c"performRequests:error:"),
            requests,
            &mut error,
        );
        if !ok {
            anyhow::bail!("vision text recognition failed: {}", error_message(error));
        }
        Ok(observation_text(msg0(request.get(), sel(c"results"))))
    }
}

pub(super) unsafe fn recognition_languages() -> *mut c_void {
    unsafe {
        let hans = ns_string(c"zh-Hans");
        let hant = ns_string(c"zh-Hant");
        let english = ns_string(c"en-US");
        if hans.is_none() || hant.is_none() || english.is_none() {
            return std::ptr::null_mut();
        }
        ns_array(&[hans.unwrap(), hant.unwrap(), english.unwrap()]).unwrap_or(std::ptr::null_mut())
    }
}

pub(super) unsafe fn observation_text(results: *mut c_void) -> String {
    unsafe {
        if results.is_null() {
            return String::new();
        }
        let count = msg_usize_ret(results, sel(c"count"));
        let mut lines = Vec::new();
        for index in 0..count {
            let observation = msg_index(results, sel(c"objectAtIndex:"), index);
            if observation.is_null() {
                continue;
            }
            let candidates = msg_index(observation, sel(c"topCandidates:"), 1);
            if candidates.is_null() || msg_usize_ret(candidates, sel(c"count")) == 0 {
                continue;
            }
            let best = msg_index(candidates, sel(c"objectAtIndex:"), 0);
            let text = ns_to_string(msg0(best, sel(c"string")));
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                lines.push(trimmed.to_string());
            }
        }
        lines.join("\n")
    }
}

pub(super) unsafe fn error_message(error: *mut c_void) -> String {
    unsafe {
        if error.is_null() {
            return "unknown Vision error".to_string();
        }
        let text = ns_to_string(msg0(error, sel(c"localizedDescription")));
        if text.is_empty() {
            "unknown Vision error".to_string()
        } else {
            text
        }
    }
}

pub(super) unsafe fn ns_array(items: &[*mut c_void]) -> anyhow::Result<*mut c_void> {
    unsafe {
        let array = msg_objects(
            class(c"NSArray")?,
            sel(c"arrayWithObjects:count:"),
            items.as_ptr(),
            items.len(),
        );
        if array.is_null() {
            anyhow::bail!("failed to create NSArray");
        }
        Ok(array)
    }
}

pub(super) fn dimension(value: isize) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

pub(super) unsafe fn data_to_vec(data: *mut c_void) -> Option<Vec<u8>> {
    unsafe {
        if data.is_null() {
            return None;
        }
        let len = msg_usize_ret(data, sel(c"length"));
        if len == 0 {
            return None;
        }
        let bytes = msg0(data, sel(c"bytes")) as *const u8;
        if bytes.is_null() {
            return None;
        }
        Some(std::slice::from_raw_parts(bytes, len).to_vec())
    }
}

pub(super) unsafe fn ns_to_string(value: *mut c_void) -> String {
    unsafe {
        if value.is_null() {
            return String::new();
        }
        let ptr = msg0(value, sel(c"UTF8String")) as *const c_char;
        if ptr.is_null() {
            return String::new();
        }
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}

pub(super) unsafe fn ns_string(text: &CStr) -> Option<*mut c_void> {
    unsafe {
        let value = msg1(
            class(c"NSString").ok()?,
            sel(c"stringWithUTF8String:"),
            text.as_ptr().cast(),
        );
        if value.is_null() { None } else { Some(value) }
    }
}

pub(super) unsafe fn class(name: &CStr) -> anyhow::Result<*mut c_void> {
    unsafe {
        let value = objc_getClass(name.as_ptr());
        if value.is_null() {
            anyhow::bail!("missing Objective-C class {}", name.to_string_lossy());
        }
        Ok(value)
    }
}

pub(super) fn sel(name: &CStr) -> *const c_void {
    unsafe { sel_registerName(name.as_ptr()) }
}

pub(super) fn objc_yes() -> ObjcBool {
    #[cfg(target_arch = "aarch64")]
    {
        true
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        1
    }
}

pub(super) fn objc_truthy(value: ObjcBool) -> bool {
    #[cfg(target_arch = "aarch64")]
    {
        value
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        value != 0
    }
}
