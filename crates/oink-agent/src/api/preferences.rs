//! Local process preferences. Owner options are edited separately.
use crate::config::{LogLevel, LogMaxMb, UiLanguage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiPreferences {
    pub ui_language: UiLanguage,
    pub show_status_icon: bool,
    pub log_level: LogLevel,
    pub log_max_mb: LogMaxMb,
}
impl From<&crate::config::Settings> for UiPreferences {
    fn from(settings: &crate::config::Settings) -> Self {
        Self {
            ui_language: settings.ui_language,
            show_status_icon: settings.show_status_icon,
            log_level: settings.log_level,
            log_max_mb: settings.log_max_mb,
        }
    }
}
impl UiPreferences {
    pub(crate) fn apply(&self, settings: &mut crate::config::Settings) {
        settings.ui_language = self.ui_language;
        settings.show_status_icon = self.show_status_icon;
        settings.log_level = self.log_level;
        settings.log_max_mb = self.log_max_mb;
    }
}
