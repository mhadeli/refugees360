mod ai;
mod config;
mod connectors;
mod db;
mod error;
mod models;
mod routes;

use std::{net::SocketAddr, time::Duration};

use axum::{
    Router,
    routing::{delete, get, post},
};
use reqwest::Client;
use tower_http::{
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
use tracing::info;
use tracing_subscriber::{EnvFilter, fmt};

use crate::{
    ai::{gemini::GeminiClient, orchestrator::Orchestrator},
    config::AppConfig,
    connectors::{
        context::ContextClient, eurostat::EurostatClient, fts::FtsClient, gdelt::GdeltClient,
        hapi::HapiClient, unhcr::UnhcrClient, worldbank::WorldBankClient,
    },
    db::Database,
};

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub db: Database,
    pub orchestrator: Orchestrator,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = AppConfig::from_env();

    fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("refugee360=info,tower_http=info")),
        )
        .init();

    let db = Database::connect(&config.database_url).await?;

    let http = Client::builder()
        .timeout(Duration::from_secs(45))
        .user_agent("Refugee360/0.1 (humanitarian-analytics)")
        .build()?;

    let unhcr = UnhcrClient::new(http.clone(), db.clone());
    let fts = FtsClient::new(http.clone(), db.clone());
    let context = ContextClient::new(http.clone(), db.clone(), config.reliefweb_appname.clone());
    let worldbank = WorldBankClient::new(http.clone(), db.clone());
    let eurostat = EurostatClient::new(http.clone(), db.clone());
    let gdelt = GdeltClient::new(http.clone(), db.clone());
    let hapi = HapiClient::new(http.clone(), db.clone(), config.hdx_hapi_email.clone());
    let gemini = config
        .gemini_api_key
        .as_ref()
        .map(|key| GeminiClient::new(http.clone(), key.clone(), config.gemini_model.clone()));

    let orchestrator = Orchestrator {
        db: db.clone(),
        unhcr,
        fts,
        context,
        worldbank,
        eurostat,
        gdelt,
        hapi,
        gemini,
    };

    let state = AppState {
        config: config.clone(),
        db,
        orchestrator,
    };

    let api_router = Router::new()
        .route("/health", get(routes::health))
        .route("/overview", get(routes::overview::global_overview))
        .route("/corridors", get(routes::overview::corridors_by_year))
        .route(
            "/corridors/timeline",
            get(routes::overview::corridors_timeline),
        )
        .route("/chat", post(routes::chat::chat_stream))
        .route("/conversations", get(routes::chat::list_conversations))
        .route(
            "/conversations/{id}",
            get(routes::chat::get_conversation_messages).delete(routes::chat::delete_conversation),
        )
        .route(
            "/pinned",
            get(routes::pinned::list_pinned).post(routes::pinned::create_pinned),
        )
        .route("/pinned/{id}", delete(routes::pinned::delete_pinned));

    let static_service =
        ServeDir::new("web/dist").not_found_service(ServeFile::new("web/dist/index.html"));

    let app = Router::new()
        .nest("/api", api_router)
        .fallback_service(static_service)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    info!(
        "Refugee360 listening on http://{} (Gemini configured: {}, model: {})",
        addr,
        config.gemini_api_key.is_some(),
        config.gemini_model
    );

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
