use crate::tr_format;
use crate::stability::WorkerEvent;

/// 两个核心之间的停顿。
pub const DELAY_BETWEEN_CORES_SECONDS: u32 = 5;

/// 在自带的默认配置上修改；每个核心只测一轮，自动调整偏移始终关闭。
pub fn build_config(default_config: &str, cores: &[u32], core_seconds: u32) -> String {
    let order = cores.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
    let settings = [
        ("useConfigFile", String::new()),
        ("stressTestProgram", "PRIME95".to_string()),
        ("runtimePerCore", format!("{core_seconds}s")),
        ("coreTestOrder", order),
        ("coresToIgnore", String::new()),
        ("maxIterations", "1".to_string()),
        ("skipCoreOnError", "1".to_string()),
        ("stopOnError", "0".to_string()),
        ("delayBetweenCores", DELAY_BETWEEN_CORES_SECONDS.to_string()),
        ("beepOnError", "0".to_string()),
        ("flashOnError", "0".to_string()),
        ("enableAutomaticAdjustment", "0".to_string()),
        ("enableResumeAfterUnexpectedExit", "0".to_string()),
        // 写事件日志需要管理员权限。
        ("useWindowsEventLog", "0".to_string()),
        ("enableUpdateCheck", "0".to_string()),
    ];
    default_config
        .lines()
        .map(|line| {
            let key = line.split('=').next().unwrap_or_default().trim();
            match settings.iter().find(|(name, _)| line.contains('=') && *name == key) {
                Some((name, value)) => format!("{name} = {value}"),
                None => line.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// 从 CoreCycler 的日志里读出每个核心的结果。
#[derive(Debug, Default)]
pub struct LogParser {
    current: Option<u32>,
    /// 已经报错的核心；错误内容在下一行。
    failing: Option<u32>,
}

impl LogParser {
    pub fn parse(&mut self, line: &str) -> Option<WorkerEvent> {
        // 详细日志以 + 开头，其中会重复出现同样的文字。
        if line.trim_start().starts_with('+') {
            return None;
        }
        if let Some((_, rest)) = line.split_once(" - Set to Core ") {
            let core = leading_number(rest)?;
            self.current = Some(core);
            return Some(WorkerEvent::CoreStarted { core });
        }
        if line.trim_start().starts_with("Test completed in ") {
            return self.current.take().map(|core| WorkerEvent::CorePassed { core });
        }
        if let Some(rest) = line.strip_prefix("ERROR: At Core ") {
            self.current = None;
            self.failing = leading_number(rest).or(self.failing);
            return None;
        }
        if let Some(message) = line.strip_prefix("ERROR MESSAGE: ") {
            return self.failing.map(|core| WorkerEvent::CoreError { core, message: message.trim().to_string() });
        }
        if line.starts_with("NOTE: A \"CPULOAD\" error") {
            return self.failing.map(|core| WorkerEvent::CoreLowLoad { core });
        }
        line.strip_prefix("FATAL ERROR:")
            .map(|message| WorkerEvent::Failed { message: tr_format!("CoreCycler error: {}", "CoreCycler 出错：{}", message.trim()) })
    }
}

fn leading_number(text: &str) -> Option<u32> {
    let digits = text.chars().take_while(char::is_ascii_digit).collect::<String>();
    digits.parse().ok()
}
