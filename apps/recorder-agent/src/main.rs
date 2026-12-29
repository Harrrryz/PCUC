use recorder_agent::{
    app,
    config::{AppConfig, AppMode},
    session::export,
    stability::{worker, WORKER_ARGUMENT},
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some(WORKER_ARGUMENT) {
        return worker::run();
    }
    let config = AppConfig::from_env();

    match &config.mode {
        AppMode::Record => app::run(config).await,
        AppMode::Serve => app::serve_recordings(config).await,
        AppMode::ExportSessionJson { session_id } => {
            let exported = export::export_session_json(&config.db_path, session_id)?;
            println!("{exported}");
            Ok(())
        }
    }
}
