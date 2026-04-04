use async_graphql::{
    dynamic::Schema,
    http::{playground_source, GraphQLPlaygroundConfig},
};
use async_graphql_axum::GraphQLRequest;
use loco_rs::prelude::*;
use sea_orm::{Condition, QueryFilter};
use seaography::async_graphql;
use tracing::warn;

async fn graphql_playground() -> Result<Response> {
    // Setup GraphQL playground web and specify the endpoint for GraphQL resolver
    let config =
        GraphQLPlaygroundConfig::new("/api/graphql").with_header("Authorization", "AUTO_TOKEN");

    let res = playground_source(config).replace(
        r#""Authorization":"AUTO_TOKEN""#,
        r#""Authorization":`Bearer ${localStorage.getItem('auth_token')}`"#,
    );

    Ok(Response::new(res.into()))
}

async fn graphql_handler(
    auth: auth::JWT,
    State(ctx): State<AppContext>,
    gql_req: GraphQLRequest,
) -> Result<async_graphql_axum::GraphQLResponse, (axum::http::StatusCode, &'static str)> {
    let pid = auth.claims.pid;
    let django_user = crate::models::users_user::Entity::find()
        .filter(
            Condition::any()
                .add(crate::models::users_user::Column::Email.eq(pid.clone()))
                .add(crate::models::users_user::Column::Username.eq(pid.clone())),
        )
        .one(&ctx.db)
        .await
        .map_err(|_| {
            (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Database error",
            )
        })?;

    let legacy_user = if django_user.is_none() {
        crate::models::user::Entity::find()
            .filter(crate::models::user::Column::Email.eq(pid))
            .one(&ctx.db)
            .await
            .map_err(|_| {
                (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "Database error",
                )
            })?
    } else {
        None
    };

    let user_id = match (django_user, legacy_user) {
        (Some(user), _) => user.id,
        (None, Some(user)) => user.id,
        (None, None) => {
            warn!("JWT subject was valid but no matching users_user row was found; continuing with anonymous user context");
            0
        }
    };

    let mut gql_req = gql_req.into_inner();
    gql_req = gql_req.data(seaography::UserContext { user_id });

    let schema: Schema = ctx.shared_store.get().ok_or((
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        "GraphQL not setup",
    ))?;
    let res = schema.execute(gql_req).await.into();

    Ok(res)
}

pub fn routes() -> Routes {
    Routes::new()
        // GraphQL route prefix
        .prefix("graphql")
        // Serving the GraphQL playground web
        .add("/", get(graphql_playground))
        // Handling GraphQL request
        .add("/", post(graphql_handler))
}
