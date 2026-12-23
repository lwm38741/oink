use super::*;

impl Node {
    #[cfg(any(target_os = "macos", windows))]
    fn system_appearance_changed(&self, dark: bool) {
        self.inner.system_dark.store(dark, Ordering::Release);
        self.apply_notification_preferences();
    }

    pub(super) fn watch_system_appearance(&self) {
        #[cfg(any(target_os = "macos", windows))]
        {
            let weak = Arc::downgrade(&self.inner);
            let watch = move || {
                crate::appearance::watch_system_theme(move |dark| {
                    if let Some(inner) = weak.upgrade() {
                        Node { inner }.system_appearance_changed(dark);
                    }
                })
            };
            #[cfg(windows)]
            self.system_appearance_changed(crate::appearance::system_dark());
            watch();
        }
    }
}
