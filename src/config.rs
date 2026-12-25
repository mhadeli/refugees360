use std::env;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub gemini_api_key: Option<String>,
    pub gemini_model: String,
    pub reliefweb_appname: Option<String>,
    pub hdx_hapi_email: Option<String>,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let _ = dotenvy::dotenv();

        let host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port = env::var("PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(3001);
        let database_url = env::var("DATABASE_URL")
            .unwrap_or_else(|_| "sqlite://refugee360.db?mode=rwc".to_string());
        let gemini_api_key = env::var("GEMINI_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != "your_gemini_api_key_here");
        let gemini_model = env::var("GEMINI_MODEL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "gemini-3.5-flash-lite".to_string());
        let reliefweb_appname = env::var("RELIEFWEB_APPNAME")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let hdx_hapi_email = env::var("HDX_HAPI_EMAIL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        Self {
            host,
            port,
            database_url,
            gemini_api_key,
            gemini_model,
            reliefweb_appname,
            hdx_hapi_email,
        }
    }
}
