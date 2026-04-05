use std::sync::Arc;

use actix_web::{
    http::{header, StatusCode},
    web::{self, Data, Json, ServiceConfig},
    HttpRequest, HttpResponse, Scope,
};
use async_graphql::{
    dynamic::Schema,
    http::{playground_source, GraphQLPlaygroundConfig},
};
use async_graphql_actix_web::{GraphQLRequest, GraphQLResponse};
use bcrypt::verify as verify_password_hash;
use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use sea_orm::{
    prelude::DateTime,
    ColumnTrait, Condition, DatabaseConnection, EntityTrait, QueryFilter,
};
use sea_orm_pro::{ConfigParser, JsonCfg};
use seaography::lazy_static;
use serde::{Deserialize, Serialize};

use crate::{graphql::query_root, models};

const DEFAULT_ADMIN_BASE_PATH: &str = "/admin";
const CONFIG_ROOT: &str = "pro_admin";
const DEFAULT_TOKEN_EXPIRATION_SECS: u64 = 7 * 24 * 60 * 60;

lazy_static::lazy_static! {
    static ref CONFIG: JsonCfg = ConfigParser::new().load_config(CONFIG_ROOT).unwrap();
}

/// Type alias for GraphQL schema builder functions.
/// Takes database connection, depth limit, and complexity limit,
/// and returns a built GraphQL schema.
pub type SchemaBuilder = Box<dyn Fn(DatabaseConnection, Option<usize>, Option<usize>) -> Result<Schema, async_graphql::dynamic::SchemaError> + Send + Sync>;

#[derive(Clone)]
pub struct SeaOrmProActixOptions {
    pub db: DatabaseConnection,
    pub jwt_secret: String,
    pub production: bool,
    pub admin_base_path: String,
    pub graphql_depth: Option<usize>,
    pub graphql_complexity: Option<usize>,
    pub token_expiration_secs: u64,
    custom_schema: Option<Schema>,
}

impl SeaOrmProActixOptions {
    pub fn new(db: DatabaseConnection, jwt_secret: impl Into<String>) -> Self {
        Self {
            db,
            jwt_secret: jwt_secret.into(),
            production: false,
            admin_base_path: DEFAULT_ADMIN_BASE_PATH.to_string(),
            graphql_depth: Some(100),
            graphql_complexity: Some(1000),
            token_expiration_secs: DEFAULT_TOKEN_EXPIRATION_SECS,
            custom_schema: None,
        }
    }

    pub fn with_production(mut self, production: bool) -> Self {
        self.production = production;
        self
    }

    pub fn with_admin_base_path(mut self, admin_base_path: impl Into<String>) -> Self {
        self.admin_base_path = admin_base_path.into();
        self
    }

    pub fn with_graphql_limits(
        mut self,
        depth: Option<usize>,
        complexity: Option<usize>,
    ) -> Self {
        self.graphql_depth = depth;
        self.graphql_complexity = complexity;
        self
    }

    pub fn with_token_expiration_secs(mut self, token_expiration_secs: u64) -> Self {
        self.token_expiration_secs = token_expiration_secs;
        self
    }

    /// Set a custom GraphQL schema.
    ///
    /// This is useful when you want to use entities from a different location
    /// or with custom modifications instead of sea-orm-pro's built-in entities.
    ///
    /// # Example
    /// ```ignore
    /// let custom_schema = build_my_schema(db.clone())?;
    /// let options = SeaOrmProActixOptions::new(db, jwt_secret)
    ///     .with_custom_schema(custom_schema);
    /// ```
    pub fn with_custom_schema(mut self, schema: Schema) -> Self {
        self.custom_schema = Some(schema);
        self
    }
}

#[derive(Debug)]
pub enum SeaOrmProActixError {
    InvalidOptions(String),
    SchemaBuild(async_graphql::dynamic::SchemaError),
}

impl std::fmt::Display for SeaOrmProActixError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidOptions(msg) => write!(f, "invalid SeaORM Pro Actix options: {msg}"),
            Self::SchemaBuild(err) => write!(f, "failed to build GraphQL schema: {err}"),
        }
    }
}

impl std::error::Error for SeaOrmProActixError {}

#[derive(Clone)]
pub struct SeaOrmProActixConfigurator {
    state: Arc<SeaOrmProActixState>,
}

impl SeaOrmProActixConfigurator {
    pub fn new(options: SeaOrmProActixOptions) -> Result<Self, SeaOrmProActixError> {
        if options.jwt_secret.trim().is_empty() {
            return Err(SeaOrmProActixError::InvalidOptions(
                "jwt_secret cannot be empty".to_string(),
            ));
        }

        let schema = if let Some(custom_schema) = options.custom_schema {
            custom_schema
        } else {
            query_root::schema(
                options.db.clone(),
                options.graphql_depth,
                options.graphql_complexity,
            )
            .map_err(SeaOrmProActixError::SchemaBuild)?
        };

        let state = SeaOrmProActixState {
            db: options.db,
            jwt_secret: options.jwt_secret,
            production: options.production,
            admin_base_path: normalize_base_path(&options.admin_base_path),
            token_expiration_secs: options.token_expiration_secs,
            schema,
        };

        Ok(Self {
            state: Arc::new(state),
        })
    }

    pub fn configure(&self, cfg: &mut ServiceConfig) {
        let state = Data::new(self.state.clone());
        cfg.service(admin_scope(state));
    }
}

struct SeaOrmProActixState {
    db: DatabaseConnection,
    jwt_secret: String,
    production: bool,
    admin_base_path: String,
    token_expiration_secs: u64,
    schema: Schema,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct DashboardBody {
    pub graph: String,
    pub from: Option<DateTime>,
    pub to: Option<DateTime>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct PasswordLoginParams {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub pid: String,
    pub name: String,
    pub is_verified: bool,
}

#[derive(Debug, Deserialize, Serialize)]
struct JwtClaims {
    pid: String,
    exp: usize,
}

fn create_token(secret: &str, pid: &str, ttl_secs: u64) -> Result<String, HttpResponse> {
    let expiry = Utc::now().timestamp().saturating_add(ttl_secs as i64).max(0) as usize;
    let claims = JwtClaims {
        pid: pid.to_string(),
        exp: expiry,
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|_| {
        HttpResponse::InternalServerError().json(serde_json::json!({
            "error": "failed to generate auth token"
        }))
    })
}

fn verify_password(plain_text: &str, stored_hash: &str) -> bool {
    verify_password_hash(plain_text, stored_hash).unwrap_or(false)
}

fn normalize_base_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return DEFAULT_ADMIN_BASE_PATH.to_string();
    }

    if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

fn unauthorized_response() -> HttpResponse {
    HttpResponse::Unauthorized().json(serde_json::json!({ "error": "unauthorized" }))
}

fn token_from_header(req: &HttpRequest) -> Option<&str> {
    let header_value = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
    header_value.strip_prefix("Bearer ")
}

fn decode_claims(token: &str, secret: &str) -> Result<JwtClaims, HttpResponse> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;

    decode::<JwtClaims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )
    .map(|token_data| token_data.claims)
    .map_err(|_| unauthorized_response())
}

fn authorized_claims(req: &HttpRequest, secret: &str) -> Result<JwtClaims, HttpResponse> {
    let token = token_from_header(req).ok_or_else(unauthorized_response)?;
    decode_claims(token, secret)
}

async fn admin_config(state: Data<Arc<SeaOrmProActixState>>) -> HttpResponse {
    if state.production {
        HttpResponse::Ok().json(&*CONFIG)
    } else {
        match ConfigParser::new().load_config(CONFIG_ROOT) {
            Ok(config) => HttpResponse::Ok().json(config),
            Err(err) => HttpResponse::InternalServerError().json(serde_json::json!({
                "error": format!("failed to load config: {err}")
            })),
        }
    }
}

async fn dashboard(
    req: HttpRequest,
    state: Data<Arc<SeaOrmProActixState>>,
    _body: Json<DashboardBody>,
) -> HttpResponse {
    if authorized_claims(&req, &state.jwt_secret).is_err() {
        return unauthorized_response();
    }

    HttpResponse::build(StatusCode::NOT_FOUND).finish()
}

async fn login(
    state: Data<Arc<SeaOrmProActixState>>,
    params: Json<PasswordLoginParams>,
) -> HttpResponse {
    let params = params.into_inner();

    let django_user = match models::users_user::Entity::find()
        .filter(models::users_user::Column::Email.eq(&params.email))
        .one(&state.db)
        .await
    {
        Ok(user) => user,
        Err(err) => {
            return HttpResponse::InternalServerError().json(serde_json::json!({
                "error": format!("database error: {err}")
            }))
        }
    };

    if let Some(user) = django_user {
        if verify_password(&params.password, &user.password) {
            let token = match create_token(
                &state.jwt_secret,
                &params.email,
                state.token_expiration_secs,
            ) {
                Ok(token) => token,
                Err(response) => return response,
            };

            let response = LoginResponse {
                token,
                pid: user.email,
                name: user.username,
                is_verified: user.is_email_verified,
            };
            return HttpResponse::Ok().json(response);
        }
    }

    let legacy_user = match models::user::Entity::find()
        .filter(models::user::Column::Email.eq(&params.email))
        .one(&state.db)
        .await
    {
        Ok(user) => user,
        Err(err) => {
            return HttpResponse::InternalServerError().json(serde_json::json!({
                "error": format!("database error: {err}")
            }))
        }
    };

    let Some(legacy_user) = legacy_user else {
        return unauthorized_response();
    };

    if !verify_password(&params.password, &legacy_user.password) {
        return unauthorized_response();
    }

    let token = match create_token(&state.jwt_secret, &params.email, state.token_expiration_secs) {
        Ok(token) => token,
        Err(response) => return response,
    };

    HttpResponse::Ok().json(LoginResponse {
        token,
        pid: legacy_user.email,
        name: legacy_user.name,
        is_verified: true,
    })
}

async fn current(req: HttpRequest, state: Data<Arc<SeaOrmProActixState>>) -> HttpResponse {
    let claims = match authorized_claims(&req, &state.jwt_secret) {
        Ok(claims) => claims,
        Err(response) => return response,
    };

    HttpResponse::Ok().json(serde_json::json!({
        "pid": claims.pid,
        "name": claims.pid,
        "email": claims.pid,
    }))
}

async fn graphql_playground(state: Data<Arc<SeaOrmProActixState>>) -> HttpResponse {
    let endpoint = format!("{}/graphql", state.admin_base_path);
    let config = GraphQLPlaygroundConfig::new(&endpoint).with_header("Authorization", "AUTO_TOKEN");

    let html = playground_source(config).replace(
        r#""Authorization":"AUTO_TOKEN""#,
        r#""Authorization":`Bearer ${localStorage.getItem('auth_token')}`"#,
    );

    HttpResponse::Ok()
        .content_type("text/html; charset=utf-8")
        .body(html)
}

async fn graphql_handler(
    req: HttpRequest,
    state: Data<Arc<SeaOrmProActixState>>,
    gql_req: GraphQLRequest,
) -> GraphQLResponse {
    let claims = match authorized_claims(&req, &state.jwt_secret) {
        Ok(claims) => claims,
        Err(_) => {
            let response = async_graphql::Response::from_errors(vec![async_graphql::ServerError::new(
                "unauthorized",
                None,
            )]);
            return GraphQLResponse::from(response);
        }
    };

    let pid = claims.pid;
    let django_user = models::users_user::Entity::find()
        .filter(
            Condition::any()
                .add(models::users_user::Column::Email.eq(pid.clone()))
                .add(models::users_user::Column::Username.eq(pid.clone())),
        )
        .one(&state.db)
        .await
        .ok()
        .flatten();

    let legacy_user = if django_user.is_none() {
        models::user::Entity::find()
            .filter(models::user::Column::Email.eq(pid))
            .one(&state.db)
            .await
            .ok()
            .flatten()
    } else {
        None
    };

    let user_id = match (django_user, legacy_user) {
        (Some(user), _) => user.id,
        (None, Some(user)) => user.id,
        (None, None) => 0,
    };

    let request = gql_req
        .into_inner()
        .data(seaography::UserContext { user_id });

    GraphQLResponse::from(state.schema.execute(request).await)
}

fn admin_scope(state: Data<Arc<SeaOrmProActixState>>) -> Scope {
    web::scope(&state.admin_base_path)
        .app_data(state)
        .route("/config", web::get().to(admin_config))
        .route("/dashboard", web::post().to(dashboard))
        .service(
            web::scope("/auth")
                .route("/login", web::post().to(login)),
        )
        .service(
            web::scope("/user")
                .route("/current", web::get().to(current)),
        )
        .service(
            web::scope("/graphql")
                .route("", web::get().to(graphql_playground))
                .route("", web::post().to(graphql_handler))
                .route("/", web::get().to(graphql_playground))
                .route("/", web::post().to(graphql_handler)),
        )
}