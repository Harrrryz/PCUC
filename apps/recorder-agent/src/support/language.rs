//! 给用户看的文字有中英文两种，默认英文；界面每次请求都会说明正在用哪一种。

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    Chinese,
}

impl Language {
    /// 界面用 `Accept-Language` 发送，值是 `en` 或 `zh`。
    pub fn from_header(value: &str) -> Self {
        if value.trim_start().to_ascii_lowercase().starts_with("zh") {
            Self::Chinese
        } else {
            Self::English
        }
    }

    pub fn pick<T>(self, english: T, chinese: T) -> T {
        match self {
            Self::English => english,
            Self::Chinese => chinese,
        }
    }
}

/// 同一时间只有一个界面在用，所以整个程序共用一个设置。
static IS_CHINESE: AtomicBool = AtomicBool::new(false);

pub fn set_language(language: Language) {
    IS_CHINESE.store(language == Language::Chinese, Ordering::Relaxed);
}

pub fn current_language() -> Language {
    if IS_CHINESE.load(Ordering::Relaxed) {
        Language::Chinese
    } else {
        Language::English
    }
}

pub fn tr(english: &'static str, chinese: &'static str) -> &'static str {
    current_language().pick(english, chinese)
}

/// 带变量的文字，两种语言各写一个格式。
#[macro_export]
macro_rules! tr_format {
    ($english:literal, $chinese:literal $(, $argument:expr)* $(,)?) => {
        match $crate::support::language::current_language() {
            $crate::support::language::Language::English => format!($english $(, $argument)*),
            $crate::support::language::Language::Chinese => format!($chinese $(, $argument)*),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_english_unless_the_interface_asks_for_chinese() {
        assert_eq!(Language::from_header("zh"), Language::Chinese);
        assert_eq!(Language::from_header("zh-CN,zh;q=0.9"), Language::Chinese);
        assert_eq!(Language::from_header("en"), Language::English);
        assert_eq!(Language::from_header(""), Language::English);
        assert_eq!(Language::Chinese.pick("a", "b"), "b");
    }
}
