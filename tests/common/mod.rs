use axum::Router;
use sqlx::SqlitePool;
use std::sync::Arc;

use banglapay::app_state::AppState;
use banglapay::config::AppConfig;
use banglapay::config::routes::create_router;
use banglapay::errors::AppError;
use banglapay::models::job::JobPayload;
use banglapay::services::{DynCacheService, DynQueueService, QueueService, UserService};

pub struct MockCache;

#[async_trait::async_trait]
impl banglapay::services::cache::CacheService for MockCache {
    async fn get(&self, _key: &str) -> Result<Option<String>, AppError> {
        Ok(None)
    }
    async fn set(&self, _key: &str, _value: &str, _ttl_seconds: u64) -> Result<(), AppError> {
        Ok(())
    }
    async fn delete(&self, _key: &str) -> Result<(), AppError> {
        Ok(())
    }
}

pub struct MockQueue;

#[async_trait::async_trait]
impl QueueService for MockQueue {
    async fn publish_job(&self, _job: &JobPayload) -> Result<(), AppError> {
        Ok(())
    }
}

pub async fn setup_app() -> (Router, SqlitePool) {
    // Note: To disable encryption for tests, set API_PAYLOAD_ENCRYPTION_ENABLED=false
    // in the environment running the tests (e.g. in .env.test or CI config).
    // Mutating std::env::set_var here is unsafe in Rust 2024 and causes data races.

    // Load .env.test thread-safely
    static INIT_DOTENV: std::sync::Once = std::sync::Once::new();
    INIT_DOTENV.call_once(|| {
        let _ = dotenvy::from_filename(".env.test");
    });

    let database_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        let db_path = std::env::var("SQLITE_TEST_DB_PATH")
            .unwrap_or_else(|_| "db/payment_sync_test.db".to_string());
        format!("sqlite://{}", db_path)
    });

    let redis_url = std::env::var("REDIS_URL").unwrap_or_else(|_| {
        let pass = std::env::var("REDIS_PASSWORD")
            .expect("REDIS_PASSWORD must be set in .env.development");
        let host = std::env::var("REDIS_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port = std::env::var("REDIS_PORT").unwrap_or_else(|_| "6379".to_string());
        let db = std::env::var("REDIS_DB").unwrap_or_else(|_| "0".to_string());
        format!("redis://:{}@{}:{}/{}", pass, host, port, db)
    });

    let rabbitmq_url = std::env::var("RABBITMQ_URL").unwrap_or_else(|_| {
        let user = std::env::var("RABBITMQ_USER").unwrap_or_else(|_| "guest".to_string());
        let pass = std::env::var("RABBITMQ_PASSWORD").unwrap_or_else(|_| "guest".to_string());
        let host = std::env::var("RABBITMQ_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port = std::env::var("RABBITMQ_PORT").unwrap_or_else(|_| "5672".to_string());
        let vhost = std::env::var("RABBITMQ_VHOST").unwrap_or_else(|_| "%2f".to_string());
        format!("amqp://{}:{}@{}:{}/{}", user, pass, host, port, vhost)
    });

    let config = AppConfig {
        host: std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string()),
        port: std::env::var("PORT")
            .unwrap_or_else(|_| "3000".to_string())
            .parse()
            .unwrap_or(3000),
        database_url,
        redis_url,
        rabbitmq_url,
        jwt_secret: std::env::var("JWT_SECRET")
            .unwrap_or_else(|_| "secret_for_tests_123456789".to_string()),
        jwt_expiration_seconds: std::env::var("JWT_EXPIRATION_SECONDS")
            .unwrap_or_else(|_| "3600".to_string())
            .parse()
            .unwrap_or(3600),
    };

    let db = banglapay::infrastructure::init_db(&config)
        .await
        .expect("Failed to initialize test DB and run migrations");

    // Clean all tables exactly once at the start of the test suite run to prevent race conditions
    static DB_CLEANED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DB_CLEANED
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_ok()
    {
        sqlx::query("DELETE FROM users;")
            .execute(&db)
            .await
            .expect("Failed to delete users");
    }

    let cache_service = Arc::new(MockCache) as DynCacheService;
    let queue_publisher = Arc::new(MockQueue) as DynQueueService;
    let user_service = UserService::new(db.clone(), cache_service, config.clone());

    let state = AppState {
        user_service,
        queue_publisher,
        config,
    };

    (create_router(state), db)
}

pub fn get_gateway_key() -> String {
    std::env::var("API_GATEWAY_KEY").unwrap_or_default()
}
