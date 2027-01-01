#![allow(unused_imports)]
#[allow(unused_imports)]
use super::*;

pub(super) unsafe fn msg0(recv: *mut c_void, selector: *const c_void) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector)
    }
}

pub(super) unsafe fn msg1(
    recv: *mut c_void,
    selector: *const c_void,
    arg: *const c_void,
) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg)
    }
}

pub(super) unsafe fn msg1_void(recv: *mut c_void, selector: *const c_void, arg: *const c_void) {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void);
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg);
    }
}

pub(super) unsafe fn msg2(
    recv: *mut c_void,
    selector: *const c_void,
    first: *const c_void,
    second: *const c_void,
) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(
            *mut c_void,
            *const c_void,
            *const c_void,
            *const c_void,
        ) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, first, second)
    }
}

pub(super) unsafe fn msg_bool(
    recv: *mut c_void,
    selector: *const c_void,
    arg: *const c_void,
) -> bool {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> ObjcBool;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        objc_truthy(func(recv, selector, arg))
    }
}

pub(super) unsafe fn msg_bool_arg(recv: *mut c_void, selector: *const c_void, arg: ObjcBool) {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, ObjcBool);
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg);
    }
}

pub(super) unsafe fn msg_usize(recv: *mut c_void, selector: *const c_void, arg: usize) {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, usize);
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg);
    }
}

pub(super) unsafe fn msg_usize_ret(recv: *mut c_void, selector: *const c_void) -> usize {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector)
    }
}

pub(super) unsafe fn msg_isize(recv: *mut c_void, selector: *const c_void, arg: isize) {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, isize);
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg);
    }
}

pub(super) unsafe fn msg_isize_ret(recv: *mut c_void, selector: *const c_void) -> isize {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> isize;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector)
    }
}

pub(super) unsafe fn msg_index(
    recv: *mut c_void,
    selector: *const c_void,
    index: usize,
) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, index)
    }
}

pub(super) unsafe fn msg_usize_obj(
    recv: *mut c_void,
    selector: *const c_void,
    arg: usize,
    other: *mut c_void,
) -> *mut c_void {
    unsafe {
        type Func =
            unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_void) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg, other)
    }
}

pub(super) unsafe fn msg_objects(
    recv: *mut c_void,
    selector: *const c_void,
    objects: *const *mut c_void,
    count: usize,
) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(
            *mut c_void,
            *const c_void,
            *const *mut c_void,
            usize,
        ) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, objects, count)
    }
}

pub(super) unsafe fn msg_perform(
    recv: *mut c_void,
    selector: *const c_void,
    requests: *mut c_void,
    error: *mut *mut c_void,
) -> bool {
    unsafe {
        type Func = unsafe extern "C" fn(
            *mut c_void,
            *const c_void,
            *mut c_void,
            *mut *mut c_void,
        ) -> ObjcBool;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        objc_truthy(func(recv, selector, requests, error))
    }
}
