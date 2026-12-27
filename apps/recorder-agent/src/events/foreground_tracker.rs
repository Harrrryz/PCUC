use chrono::{DateTime, Duration, Utc};

const STABLE_TITLE_SECONDS: i64 = 2;

/// 去掉终端程序放在标题前的转圈动画和空白。
pub fn normalize_window_title(title: &str) -> &str {
    title
        .trim_start_matches(|value: char| {
            value.is_whitespace() || matches!(value, '\u{2700}'..='\u{27BF}' | '\u{2800}'..='\u{28FF}')
        })
        .trim_end()
}

/// 换软件时立即记录；同一软件内的标题（网页、文件、项目）稳定一段时间后才记录。
#[derive(Default)]
pub struct ForegroundTracker {
    current: Option<(String, u32, String)>,
    pending_title: Option<(String, DateTime<Utc>)>,
}

impl ForegroundTracker {
    /// 需要记录时返回事件的发生时间。
    pub fn observe(
        &mut self,
        now: DateTime<Utc>,
        process_name: &str,
        pid: u32,
        title: &str,
    ) -> Option<DateTime<Utc>> {
        let title = normalize_window_title(title);
        let current_title = match &self.current {
            Some((name, current_pid, current_title)) if name == process_name && *current_pid == pid => {
                current_title
            }
            _ => return Some(self.accept(process_name, pid, title, now)),
        };
        if current_title == title {
            self.pending_title = None;
            return None;
        }

        match &self.pending_title {
            Some((pending, since)) if pending == title => {
                let since = *since;
                (now - since >= Duration::seconds(STABLE_TITLE_SECONDS))
                    .then(|| self.accept(process_name, pid, title, since))
            }
            _ => {
                self.pending_title = Some((title.to_string(), now));
                None
            }
        }
    }

    fn accept(&mut self, process_name: &str, pid: u32, title: &str, at: DateTime<Utc>) -> DateTime<Utc> {
        self.current = Some((process_name.to_string(), pid, title.to_string()));
        self.pending_title = None;
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(milliseconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp_millis(milliseconds).unwrap()
    }

    #[test]
    fn records_app_switches_immediately_and_titles_once_stable() {
        let mut tracker = ForegroundTracker::default();

        assert_eq!(tracker.observe(at(0), "chrome.exe", 1, "新标签页"), Some(at(0)));
        assert_eq!(tracker.observe(at(500), "chrome.exe", 1, "bilibili"), None);
        assert_eq!(tracker.observe(at(1_500), "chrome.exe", 1, "bilibili"), None);
        assert_eq!(tracker.observe(at(2_500), "chrome.exe", 1, "bilibili"), Some(at(500)));
        assert_eq!(tracker.observe(at(9_000), "chrome.exe", 1, "bilibili"), None);
        assert_eq!(tracker.observe(at(9_500), "Code.exe", 2, "PCUC"), Some(at(9_500)));
    }

    #[test]
    fn ignores_spinners_and_titles_that_never_settle() {
        let mut tracker = ForegroundTracker::default();
        tracker.observe(at(0), "WindowsTerminal.exe", 1, "⠼ PCUC");

        for step in 1..20 {
            let title = if step % 2 == 0 { "⠴ PCUC".to_string() } else { format!("进度 {step}%") };
            assert_eq!(tracker.observe(at(step * 500), "WindowsTerminal.exe", 1, &title), None);
        }
    }
}
