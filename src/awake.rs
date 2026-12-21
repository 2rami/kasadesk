/// 창이 가려지면 macOS 가 App Nap 으로 이 앱의 타이머·스레드를 늦춘다. 그러면 장을 늦게 받아 보내는 쪽이 밀린 장을
/// 버리고 키프레임부터 다시 보내, 돌아왔을 때 그림이 멎었다가 따라온다. 원격 화면을 보는 동안만 막는다.
#[derive(Default)]
pub struct Awake {
    #[cfg(target_os = "macos")]
    activity: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>,
}

impl Awake {
    pub fn hold(&mut self, on: bool) {
        #[cfg(target_os = "macos")]
        {
            use objc2::msg_send;
            use objc2::runtime::{AnyClass, AnyObject};
            if on == self.activity.is_some() {
                return;
            }
            let Some(class) = AnyClass::get(c"NSProcessInfo") else { return };
            let info: *mut AnyObject = unsafe { msg_send![class, processInfo] };
            if info.is_null() {
                return;
            }
            match self.activity.take() {
                Some(held) => {
                    let _: () = unsafe { msg_send![info, endActivity: &*held] };
                }
                None => {
                    // UserInitiatedAllowingIdleSystemSleep | LatencyCritical — 타이머를 미루지 않되 화면 끄기·잠자기는 막지 않는다.
                    let options: u64 = (0x00FF_FFFF & !(1u64 << 20)) | 0xFF_0000_0000;
                    let Some(string) = AnyClass::get(c"NSString") else { return };
                    let reason: *mut AnyObject = unsafe { msg_send![string, stringWithUTF8String: c"KasaDesk remote screen".as_ptr()] };
                    self.activity = unsafe { msg_send![info, beginActivityWithOptions: options, reason: reason] };
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = on;
    }
}
