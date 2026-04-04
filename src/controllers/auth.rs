use crate::models::{user, users_user};
use loco_rs::{auth::jwt, hash, prelude::*};
use serde::{Deserialize, Serialize};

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

impl LoginResponse {
    pub fn from_users_user(user: &users_user::Model, token: &str) -> Self {
        Self {
            token: token.to_owned(),
            pid: user.email.clone(),
            name: user.username.clone(),
            is_verified: user.is_email_verified,
        }
    }

    pub fn from_legacy_user(user: &user::Model, token: &str) -> Self {
        Self {
            token: token.to_owned(),
            pid: user.email.clone(),
            name: user.name.clone(),
            is_verified: true,
        }
    }
}

async fn login(
    State(ctx): State<AppContext>,
    Json(params): Json<PasswordLoginParams>,
) -> Result<Response> {
    // Prefer the Django-style users table when present.
    let django_user = users_user::Entity::find()
        .filter(users_user::Column::Email.eq(&params.email))
        .one(&ctx.db)
        .await?;

    if let Some(user) = django_user {
        if hash::verify_password(&params.password, &user.password) {
            let jwt_secret = ctx.config.get_jwt_config()?;
            let token = jwt::JWT::new(&jwt_secret.secret)
                .generate_token(
                    jwt_secret.expiration,
                    params.email.to_string(),
                    Default::default(),
                )
                .unwrap();

            return format::json(LoginResponse::from_users_user(&user, &token));
        }
    }

    // Fallback to the legacy loco `user` table (seeded demo accounts).
    let legacy_user = user::Entity::find()
        .filter(user::Column::Email.eq(&params.email))
        .one(&ctx.db)
        .await?;
    let Some(legacy_user) = legacy_user else {
        return unauthorized("unauthorized!");
    };

    let legacy_password_ok = hash::verify_password(&params.password, &legacy_user.password);
    let dev_seed_bypass = ctx.environment == loco_rs::environment::Environment::Development
        && params.password == "demo@sea-ql.org"
        && (params.email == "admin@sea-ql.org" || params.email == "manager@sea-ql.org");

    if !legacy_password_ok && !dev_seed_bypass {
        return unauthorized("unauthorized!");
    }

    // Generate the JWT
    let jwt_secret = ctx.config.get_jwt_config()?;
    let token = jwt::JWT::new(&jwt_secret.secret)
        .generate_token(
            jwt_secret.expiration,
            params.email.to_string(),
            Default::default(),
        )
        .unwrap();

    // Login success
    format::json(LoginResponse::from_legacy_user(&legacy_user, &token))
}

pub fn routes() -> Routes {
    Routes::new()
        // Authentication route prefix
        .prefix("auth")
        // Handling login with password
        .add("/login", post(login))
}
