# SeaORM Pro

<img src="https://www.sea-ql.org/sea-orm-pro/img/01_banner.png" width="100%"/>


## Installation

## Actix Web Integration

You can also consume this crate as an Actix Web module and mount SeaORM Pro admin routes into an existing server.

Enable the Actix integration feature:

```toml
[dependencies]
sea-orm-pro-backend = { path = "../sea-orm-pro", default-features = false, features = ["actix-integration", "sqlx-postgres"] }
```

Mount it in your Actix application:

```rust
use sea_orm_pro_backend::actix_integration::{SeaOrmProActixConfigurator, SeaOrmProActixOptions};

let sea_orm_pro_admin = SeaOrmProActixConfigurator::new(
    SeaOrmProActixOptions::new(db.clone(), secret_key.clone())
        .with_production(!debug)
        .with_admin_base_path("/admin"),
)?;

HttpServer::new(move || {
    let sea_orm_pro_admin = sea_orm_pro_admin.clone();

    App::new()
        .configure(move |cfg| sea_orm_pro_admin.configure(cfg))
});
```

This keeps your app and SeaORM Pro routes on the same Actix server process.

### Using Custom Entities

If you want to use SeaORM Pro admin interface with your own Sea-ORM entities instead of the built-in ones:

1. Build your own GraphQL schema using seaography:

```rust
use sea_orm::DatabaseConnection;
use seaography::Builder;
use async_graphql::dynamic::Schema;

// Your custom entities module
mod my_entities {
    pub use super::my_generated_entities::*;
}

pub fn build_custom_schema(
    db: DatabaseConnection,
    depth: Option<usize>,
    complexity: Option<usize>,
) -> Result<Schema, async_graphql::dynamic::SchemaError> {
    let builder = Builder::new(&Default::default(), db.clone());
    
    // Register your custom entities
    let builder = register_my_entities(builder);
    
    builder
        .set_depth_limit(depth)
        .set_complexity_limit(complexity)
        .schema_builder()
        .data(db)
        .finish()
}

// Helper to register your entities (similar to sea-orm-pro's register_entity_modules)
fn register_my_entities(builder: Builder) -> Builder {
    builder
        // Add your entity registrations here
}
```

2. Pass the custom schema to SeaOrmProActixConfigurator:

```rust
use sea_orm_pro_backend::actix_integration::{SeaOrmProActixConfigurator, SeaOrmProActixOptions};

let custom_schema = build_custom_schema(db.clone(), Some(100), Some(1000))?;

let sea_orm_pro_admin = SeaOrmProActixConfigurator::new(
    SeaOrmProActixOptions::new(db.clone(), secret_key.clone())
        .with_custom_schema(custom_schema)
        .with_admin_base_path("/admin"),
)?;
```

This way, the SeaORM Pro admin interface will expose your custom entities through GraphQL.

1. Modify `.env` with your database credentials, here it uses SQLite as the default database, so you don't have to setup anything.

```sh
# DATABASE_URL="mssql://sa:YourStrong()Passw0rd@localhost/AdventureWorksLT2016"
# DATABASE_URL="mysql://root:root@localhost/AdventureWorksLT2016"
# DATABASE_URL="postgres://root:root@localhost/adventureworkslt2016"
DATABASE_URL="sqlite://db.sqlite?mode=rwc"
```

2. If you want to target other databases, please enable the database backend in `Cargo.toml` accordingly:

```toml
[features]
default = ["sqlx-sqlite"] # <- change this
sqlx-mysql = ["sea-orm/sqlx-mysql"]
sqlx-postgres = ["sea-orm/sqlx-postgres"]
sqlx-sqlite = ["sea-orm/sqlx-sqlite"]
```

3. Setup database schema and seed the database

```sh
cargo run task seed_data

    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.71s
     Running `target/debug/sea-orm-pro-backend-cli task seed_data`

Reading: "Customer.csv"
Seeding Completed: "Customer.csv"
Reading: "Address.csv"
Seeding Completed: "Address.csv"
Reading: "CustomerAddress.csv"
Seeding Completed: "CustomerAddress.csv"
Reading: "SalesOrderHeader.csv"
Seeding Completed: "SalesOrderHeader.csv"
Reading: "ProductCategory.csv"
Seeding Completed: "ProductCategory.csv"
Reading: "ProductModel.csv"
Seeding Completed: "ProductModel.csv"
Reading: "Product.csv"
Seeding Completed: "Product.csv"
Reading: "SalesOrderDetail.csv"
Seeding Completed: "SalesOrderDetail.csv"
Reading: "ProductDescription.csv"
Seeding Completed: "ProductDescription.csv"
Reading: "ProductModelProductDescription.csv"
Seeding Completed: "ProductModelProductDescription.csv"
All Tables Completed Seeding!
```

4. Download the assets of admin panel frontend

```sh
sh build_tools/download_frontend.sh
```


5. Start the Loco.rs server

```sh
cargo run start

listening on [::]:8086
```

6. Visit [http://localhost:8086/admin](http://localhost:8086/admin) and login with the credentials

```
Email: admin@sea-ql.org
Password: demo@sea-ql.org
```

![](docs/demo_login.png)

![](docs/demo_table_list.png)

![](docs/demo_table_view.png)

7. Once you're happy, you can now make it your own. Run the scaffolding script to remove the demo entities from the project:

```sh
sh build_tools/scaffold.sh
```

You can modify `m20250101_000002_seed_users.rs` as needed.

Then, modify `.env` and regenerate entities using `sea-orm-cli`:

```sh
sea-orm-cli generate entity -o src/models --seaography
```

In `src/models/mod.rs`, add back `pub mod user;`:

```rust
//! `SeaORM` Entity, @generated by sea-orm-codegen

pub mod prelude;

pub mod user; // <- add this
```

You can now launch the admin panel with `cargo run start`, the migration will automatically run to seed user and rbac tables.

## License

Licensed under MIT license ([LICENSE](https://github.com/SeaQL/sea-orm-pro/blob/main/LICENSE) or <http://opensource.org/licenses/MIT>)

