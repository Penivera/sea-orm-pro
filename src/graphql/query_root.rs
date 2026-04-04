use async_graphql::{
    dynamic::*,
    extensions::{Extension, ExtensionContext, ExtensionFactory, NextParseQuery},
    parser::types::{ExecutableDocument, OperationType},
    ServerError, ServerResult, Variables,
};
use sea_orm::DatabaseConnection;
use seaography::{
    async_graphql, lazy_static, Builder, BuilderContext, LifecycleHooks, MultiLifecycleHooks,
};
use std::{env, sync::Arc};

lazy_static::lazy_static! {
    static ref CONTEXT: BuilderContext = {
        BuilderContext {
            hooks: LifecycleHooks::new( //
                MultiLifecycleHooks::default()
            ),
            ..Default::default()
        }
    };
}

pub fn schema(
    database: DatabaseConnection,
    depth: Option<usize>,
    complexity: Option<usize>,
) -> Result<Schema, SchemaError> {
    // Construct GraphQL schema
    let builder = Builder::new(&CONTEXT, database.clone());
    let builder = crate::models::register_entity_modules(builder);
    builder
        // Maximum depth of the constructed query
        .set_depth_limit(depth)
        // Maximum complexity of the constructed query
        .set_complexity_limit(complexity)
        .schema_builder()
        // GraphQL schema with database connection
        .data(database)
        .finish()
}

