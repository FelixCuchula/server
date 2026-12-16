// src/bin/devtool.rs
// Uso recomendado (alias en .cargo/config.toml):  cargo dev <comando>
//
// Regla de oro: lo que hay entre // <columnas> y // </columnas> es GENERADO y se
// reescribe siempre. Tu código a mano va fuera de esos marcadores.
//
// Variables de entorno opcionales:
//   APP_ENV=production   bloquea operaciones destructivas
//   UUID_FN=uuidv7()     función por defecto del id (usa gen_random_uuid() si tu
//                        PostgreSQL es anterior a la versión 18)

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, SaltString, rand_core::OsRng},
};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

type Res = Result<(), Box<dyn std::error::Error>>;

// Se activa si `--check` detecta que algo no coincide con la BD
static DESFASE: AtomicBool = AtomicBool::new(false);

// Tablas que "db:pull" no convierte en modelo (las maneja código propio o sqlx).
// "migrations" aparece cuando sqlx.toml renombra la tabla de control.
const IGNORAR: &[&str] = &[
    "_sqlx_migrations",
    "migrations",
    "seeds",
    "sessions",
    "roles",
    "user_roles",
];

// Nombres de columna que en Rust hay que escribir como r#nombre
const RESERVADAS: &[&str] = &[
    "type", "match", "ref", "use", "mod", "fn", "struct", "enum", "impl", "loop", "move", "static",
    "trait", "where", "async", "await", "box",
];

// Columnas sensibles: se conservan en el struct (para validación) pero nunca se serializan
const SENSIBLES: &[&str] = &["password", "token", "secret", "api_key"];

// Atributos de una columna sensible: no se serializa y puede no leerse aún (evita dead_code)
const ATTR_SENSIBLE: &str = "    #[serde(skip_serializing)]\n    #[allow(dead_code)]\n";

// Plantilla de los modelos que genera "model:generate" y "db:pull".
// Lo que hay entre // <columnas> y // </columnas> lo reescribe "db:pull".
const MODEL: &str = r#"use serde::Serialize;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

#[derive(FromRow, Serialize)]
pub struct __TIPO__ {
    // <columnas>
__CAMPOS__    // </columnas>
}

#[allow(dead_code)]
impl __TIPO__ {
    pub async fn find_all(db: &PgPool) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as("SELECT * FROM __TABLA__ ORDER BY id").fetch_all(db).await
    }

    pub async fn find_by_id(db: &PgPool, id: Uuid) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as("SELECT * FROM __TABLA__ WHERE id = $1").bind(id).fetch_optional(db).await
    }
}
"#;

// Plantilla de los controladores que genera "controller:generate"
const CONTROLLER: &str = r#"use axum::{extract::{Path, State}, http::StatusCode, Json};
use uuid::Uuid;
use crate::{models::__NOMBRE__::__TIPO__, state::AppState};

fn error_interno(e: sqlx::Error) -> StatusCode {
    tracing::error!("{e}");
    StatusCode::INTERNAL_SERVER_ERROR
}

pub async fn pub_lista(State(s): State<AppState>) -> Result<Json<Vec<__TIPO__>>, StatusCode> {
    __TIPO__::find_all(&s.db).await.map(Json).map_err(error_interno)
}

pub async fn a_detalle_get(State(s): State<AppState>, Path(id): Path<Uuid>) -> Result<Json<__TIPO__>, StatusCode> {
    __TIPO__::find_by_id(&s.db, id).await.map_err(error_interno)?.map(Json).ok_or(StatusCode::NOT_FOUND)
}
"#;

// ---------------------------------------------------------------------------
// Utilidades de entorno
// ---------------------------------------------------------------------------

fn es_produccion() -> bool {
    env::var("APP_ENV")
        .map(|v| v.eq_ignore_ascii_case("production") || v.eq_ignore_ascii_case("prod"))
        .unwrap_or(false)
}

// `db:pull --check` no escribe nada: solo falla si algo no coincide con la BD
fn modo_check() -> bool {
    env::args().any(|a| a == "--check")
}

fn database_url() -> Result<String, Box<dyn std::error::Error>> {
    env::var("DATABASE_URL").map_err(|_| "falta DATABASE_URL en .env".into())
}

// Función SQL que genera el id por defecto
fn uuid_fn() -> String {
    env::var("UUID_FN").unwrap_or_else(|_| "uuidv7()".to_string())
}

// Enmascara la URL de conexión (incluye credenciales) en cualquier texto de error
fn redactar(texto: &str) -> String {
    match env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => texto.replace(&url, "postgres://***"),
        _ => texto.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Confirmación de operaciones destructivas (bloqueadas en producción)
// ---------------------------------------------------------------------------

fn confirmar_destructiva(accion: &str) -> Res {
    if es_produccion() {
        return Err(format!("'{accion}' bloqueado en producción").into());
    }
    eprintln!("⚠️   Operación destructiva: {accion}");
    eprint!("    Escribe '{accion}' para confirmar, cualquier otra cosa cancela: ");
    io::stderr().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    if input.trim() == accion {
        Ok(())
    } else {
        Err("cancelado".into())
    }
}

// ---------------------------------------------------------------------------
// sqlx CLI: salida completa (stdout + stderr), stdin cerrado y credenciales ocultas
// ---------------------------------------------------------------------------

fn sqlx_cli(args: &[&str]) -> Res {
    // stdin cerrado: cualquier diálogo de confirmación recibe EOF en vez de
    // panicar con "not a terminal".
    let output = Command::new("sqlx")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                "no se encontró `sqlx`: instala sqlx-cli (cargo install sqlx-cli --no-default-features --features postgres,sqlx-toml)".to_string()
            } else {
                e.to_string()
            }
        })?;

    // Se unen las dos salidas: el error real puede venir en cualquiera de ellas.
    // Solo se descarta el aviso informativo sobre sqlx.toml.
    let texto = redactar(&format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ));
    let lineas: Vec<&str> = texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("Found `sqlx.toml`"))
        .collect();

    if output.status.success() {
        for l in lineas {
            println!("{l}");
        }
        return Ok(());
    }
    Err(format!("sqlx falló [{}]:\n{}", args.join(" "), lineas.join("\n")).into())
}

// ---------------------------------------------------------------------------
// Validación de identificadores
// ---------------------------------------------------------------------------

fn valid(s: &str) -> Result<String, String> {
    let ok = s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if ok {
        Ok(s.to_string())
    } else {
        Err(format!("nombre inválido: {s} (usa minúsculas)"))
    }
}

fn plural(s: &str) -> String {
    match s {
        "person" => "people".into(),
        "category" => "categories".into(),
        "status" => "statuses".into(),
        _ if s.ends_with('s') => s.into(),
        _ => format!("{s}s"),
    }
}

fn singular(s: &str) -> String {
    match s {
        "people" => "person".into(),
        "categories" => "category".into(),
        "statuses" => "status".into(),
        _ => s.strip_suffix('s').unwrap_or(s).into(),
    }
}

fn tipo(s: &str) -> String {
    s.split('_')
        .map(|p| {
            let mut c = p.chars();
            c.next()
                .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect()
}

fn es_sensible(columna: &str) -> bool {
    SENSIBLES.iter().any(|s| columna.contains(s))
}

fn campo_rust(columna: &str) -> String {
    if RESERVADAS.contains(&columna) {
        format!("r#{columna}")
    } else {
        columna.to_string()
    }
}

// ---------------------------------------------------------------------------
// Escritura de archivos: valida antes de guardar
// ---------------------------------------------------------------------------

const PLACEHOLDERS: &[&str] = &["__TIPO__", "__CAMPOS__", "__TABLA__", "__NOMBRE__"];

fn validar_contenido(ruta: &str, contenido: &str) -> Res {
    if contenido.trim().is_empty() {
        return Err(format!("contenido vacío para {ruta}").into());
    }
    for ph in PLACEHOLDERS {
        if contenido.contains(ph) {
            return Err(format!("placeholder sin reemplazar {ph} en {ruta}").into());
        }
    }
    Ok(())
}

/// Crea un archivo nuevo (scaffolding). Nunca sobrescribe.
fn create(path: &str, content: &str) -> Res {
    if Path::new(path).exists() {
        return Err(format!("ya existe: {path} (no se sobrescribe)").into());
    }
    validar_contenido(path, content)?;
    if let Some(dir) = Path::new(path).parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, content)?;
    println!("creado {path}");
    Ok(())
}

/// Reescribe el bloque generado de un modelo existente.
/// El código fuera de los marcadores no cambia. Con --check solo informa.
fn update(path: &str, content: &str) -> Res {
    validar_contenido(path, content)?;
    if modo_check() {
        DESFASE.store(true, Ordering::Relaxed);
        println!("DESACTUALIZADO {path}");
        return Ok(());
    }
    fs::write(path, content)?;
    println!("actualizado {path}");
    Ok(())
}

/// Añade `pub mod nombre;` a un mod.rs si todavía no está.
/// Si el mod.rs usa `include!(...)` (módulos generados por build.rs) NO hace nada:
/// declarar el módulo aquí además causaría "defined multiple times".
fn registrar_modulo(mod_file: &str, nombre: &str) -> Res {
    let actual = fs::read_to_string(mod_file).unwrap_or_default();
    if actual.contains("include!(") {
        return Ok(());
    }
    let linea = format!("pub mod {nombre};");
    if actual.lines().any(|l| l.trim() == linea) {
        return Ok(());
    }
    if modo_check() {
        DESFASE.store(true, Ordering::Relaxed);
        println!("FALTA `{linea}` en {mod_file}");
        return Ok(());
    }
    if let Some(dir) = Path::new(mod_file).parent() {
        fs::create_dir_all(dir)?;
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(mod_file)?;
    if !actual.is_empty() && !actual.ends_with('\n') {
        writeln!(f)?;
    }
    writeln!(f, "{linea}")?;
    println!("registrado `{linea}` en {mod_file}");
    Ok(())
}

/// Avisa si un mod.rs mezcla `include!` con `pub mod` manuales (módulos duplicados).
fn verificar_mod(mod_file: &str) {
    let actual = fs::read_to_string(mod_file).unwrap_or_default();
    if !actual.contains("include!(") {
        return;
    }
    let manuales: Vec<&str> = actual
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("pub mod ") || l.starts_with("mod "))
        .collect();
    if !manuales.is_empty() {
        println!(
            "AVISO {mod_file}: usa include! y además declara módulos a mano ({}). \
             Bórralos para evitar 'defined multiple times'.",
            manuales.join(" ")
        );
    }
}

// ---------------------------------------------------------------------------
// Generadores
// ---------------------------------------------------------------------------

fn model(name: &str, fields: &[String]) -> Res {
    let (table, file) = (plural(name), format!("src/models/{name}.rs"));
    if Path::new(&file).exists() {
        return Err(format!("ya existe: {file}").into());
    }

    let (mut sql, mut rust) = (String::new(), String::from("    pub id: Uuid,\n"));
    for field in fields {
        let parts: Vec<&str> = field.split(':').collect();
        let column = valid(parts.first().copied().unwrap_or(""))?;
        let (s, r) = match &parts[1..] {
            ["string"] => ("TEXT".to_string(), "String"),
            ["int"] => ("INTEGER".to_string(), "i32"),
            ["bool"] => ("BOOLEAN".to_string(), "bool"),
            ["decimal"] => ("NUMERIC(12,2)".to_string(), "rust_decimal::Decimal"),
            ["fecha"] => (
                "TIMESTAMPTZ DEFAULT now()".to_string(),
                "chrono::DateTime<chrono::Utc>",
            ),
            ["ref", tabla] => (format!("UUID REFERENCES {} (id)", valid(tabla)?), "Uuid"),
            _ => {
                return Err(format!(
                    "campo no soportado: {field} (usa campo:tipo o campo:ref:tabla)"
                )
                .into());
            }
        };
        sql += &format!(",\n    {column} {s} NOT NULL");
        let attr = if es_sensible(&column) { ATTR_SENSIBLE } else { "" };
        rust += &format!("{attr}    pub {}: {r},\n", campo_rust(&column));
    }

    let suffix = format!("_create_{table}");
    sqlx_cli(&["migrate", "add", "-r", &suffix[1..]])?;
    let id_default = uuid_fn();
    for entry in fs::read_dir("migrations")? {
        let path = entry?.path();
        let p = path.to_string_lossy();
        if p.ends_with(&format!("{suffix}.up.sql")) {
            fs::write(
                &path,
                format!(
                    "CREATE TABLE {table} (\n    id UUID PRIMARY KEY DEFAULT {id_default}{sql}\n);\n"
                ),
            )?;
        } else if p.ends_with(&format!("{suffix}.down.sql")) {
            fs::write(&path, format!("DROP TABLE {table};\n"))?;
        }
    }

    let code = MODEL
        .replace("__TIPO__", &tipo(name))
        .replace("__CAMPOS__", &rust)
        .replace("__TABLA__", &table);
    create(&file, &code)?;
    registrar_modulo("src/models/mod.rs", name)
}

fn controller(name: &str) -> Res {
    if !Path::new(&format!("src/models/{name}.rs")).exists() {
        return Err("primero genera el modelo".into());
    }
    let code = CONTROLLER
        .replace("__TIPO__", &tipo(name))
        .replace("__NOMBRE__", name);
    let archivo = plural(name);
    create(&format!("src/controllers/{archivo}.rs"), &code)?;
    registrar_modulo("src/controllers/mod.rs", &archivo)
}

fn seed_generate(name: &str) -> Res {
    fs::create_dir_all("seeders")?;
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    create(
        &format!("seeders/{time}_{name}.sql"),
        "-- INSERT ... ON CONFLICT DO NOTHING;\n",
    )
}

// ---------------------------------------------------------------------------
// Introspección (db:pull)
// ---------------------------------------------------------------------------

fn rust_type(sql: &str) -> Option<&'static str> {
    Some(match sql {
        "text" | "character varying" | "character" => "String",
        "smallint" => "i16",
        "integer" => "i32",
        "bigint" => "i64",
        "real" => "f32",
        "double precision" => "f64",
        "boolean" => "bool",
        "numeric" => "rust_decimal::Decimal",
        "uuid" => "Uuid",
        "timestamp with time zone" => "chrono::DateTime<chrono::Utc>",
        "timestamp without time zone" => "chrono::NaiveDateTime",
        "date" => "chrono::NaiveDate",
        "json" | "jsonb" => "serde_json::Value",
        _ => return None,
    })
}

// Reemplaza lo que hay entre // <columnas> y // </columnas>
fn replace_columns(src: &str, fields: &str) -> Option<String> {
    let a = src.find("// <columnas>")?;
    let b = src.find("// </columnas>")?;
    let start = a + src[a..].find('\n')? + 1;
    let end = src[..b].rfind('\n')? + 1;
    (start <= end).then(|| format!("{}{fields}{}", &src[..start], &src[end..]))
}

async fn pull() -> Res {
    verificar_mod("src/models/mod.rs");

    let db = sqlx::PgPool::connect(&database_url()?).await?;
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text, data_type::text, is_nullable::text
         FROM information_schema.columns
         WHERE table_schema = 'public'
         ORDER BY table_name, ordinal_position",
    )
    .fetch_all(&db)
    .await?;
    db.close().await;

    let mut tables: BTreeMap<String, String> = BTreeMap::new();
    for (table, column, kind, nullable) in rows {
        if IGNORAR.contains(&table.as_str()) {
            continue;
        }
        let Some(ty) = rust_type(&kind) else {
            println!("tipo sin soporte, se omite: {table}.{column} ({kind})");
            continue;
        };
        let ty = if nullable == "YES" {
            format!("Option<{ty}>")
        } else {
            ty.to_string()
        };
        // Las columnas sensibles se conservan (para validación) pero no se serializan
        let attr = if es_sensible(&column) { ATTR_SENSIBLE } else { "" };
        tables
            .entry(table)
            .or_default()
            .push_str(&format!("{attr}    pub {}: {ty},\n", campo_rust(&column)));
    }

    for (table, fields) in tables {
        let name = singular(&table);
        let file = format!("src/models/{name}.rs");

        if !Path::new(&file).exists() {
            if modo_check() {
                DESFASE.store(true, Ordering::Relaxed);
                println!("FALTA {file}");
                continue;
            }
            let code = MODEL
                .replace("__TIPO__", &tipo(&name))
                .replace("__CAMPOS__", &fields)
                .replace("__TABLA__", &table);
            create(&file, &code)?;
            registrar_modulo("src/models/mod.rs", &name)?;
            continue;
        }

        let src = fs::read_to_string(&file)?;
        match replace_columns(&src, &fields) {
            Some(new) if new == src => println!("sin cambios {file}"),
            Some(new) => update(&file, &new)?,
            None => {
                // Sin marcadores no se puede garantizar nada: se trata como desfase
                DESFASE.store(true, Ordering::Relaxed);
                println!("SIN MARCADORES {file} (añade // <columnas> ... // </columnas>)");
            }
        }
        registrar_modulo("src/models/mod.rs", &name)?;
    }

    if DESFASE.load(Ordering::Relaxed) {
        return Err(if modo_check() {
            "modelos desactualizados: ejecuta `db:pull`".into()
        } else {
            "hay modelos sin marcadores: revisa los avisos de arriba".into()
        });
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Seeders
// ---------------------------------------------------------------------------

// El hash Argon2 va en formato PHC ($argon2id$...), sin comillas: es seguro
// insertarlo por reemplazo de texto en el SQL del seeder.
fn password_hash() -> Result<String, Box<dyn std::error::Error>> {
    let password = env::var("SEED_PASSWORD").map_err(|_| "falta SEED_PASSWORD en .env")?;
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| e.to_string())?;
    Ok(hash.to_string())
}

async fn seed_all() -> Res {
    // En producción la base debe existir ya: solo aplicamos migraciones
    if es_produccion() {
        sqlx_cli(&["migrate", "run"])?;
    } else {
        sqlx_cli(&["database", "setup"])?;
    }

    let db = sqlx::PgPool::connect(&database_url()?).await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS seeds (name TEXT PRIMARY KEY, created_at TIMESTAMPTZ NOT NULL DEFAULT now())",
    )
    .execute(&db)
    .await?;

    fs::create_dir_all("seeders")?;
    let mut files: Vec<_> = fs::read_dir("seeders")?
        .filter_map(|e| Some(e.ok()?.path()))
        .collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "sql"));
    // Orden por nombre: el prefijo numérico define el orden (users, roles, user_roles...)
    files.sort();

    if files.is_empty() {
        println!("no hay seeders en seeders/");
    }

    // El hash se calcula una sola vez por ejecución
    let mut hash: Option<String> = None;

    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let mut tx = db.begin().await?;
        let nuevo = sqlx::query("INSERT INTO seeds (name) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(&name)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
        if !nuevo {
            tx.rollback().await?;
            println!("ya ejecutado {name}");
            continue;
        }

        let mut sql = fs::read_to_string(&file)?;
        if sql.trim().lines().all(|l| l.trim().is_empty() || l.trim_start().starts_with("--")) {
            // Archivo vacío o solo comentarios: no se registra como ejecutado
            tx.rollback().await?;
            println!("vacío, se omite {name}");
            continue;
        }
        if sql.contains("__PASSWORD_HASH__") {
            if hash.is_none() {
                hash = Some(password_hash()?);
            }
            sql = sql.replace("__PASSWORD_HASH__", hash.as_deref().unwrap());
        }
        let resultado = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await;
        if let Err(e) = resultado {
            // La transacción se revierte sola al soltarse: el seeder no queda registrado
            return Err(format!("seeder {name} falló: {e}").into());
        }
        tx.commit().await?;
        println!("sembrado {name}");
    }
    db.close().await;
    Ok(())
}

// ---------------------------------------------------------------------------
// main
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() -> Res {
    dotenvy::dotenv().ok();
    // Los flags (--check) no cuentan como argumentos posicionales
    let args: Vec<String> = env::args()
        .skip(1)
        .filter(|a| !a.starts_with("--"))
        .collect();
    let command = args.first().map(String::as_str).unwrap_or("");
    let name = || valid(args.get(1).map(String::as_str).unwrap_or(""));

    match command {
        "db:create" => sqlx_cli(&["database", "create"]),
        "db:drop" => {
            confirmar_destructiva("drop")?;
            sqlx_cli(&["database", "drop", "-y", "-f"])
        }
        "db:reset" => {
            confirmar_destructiva("reset")?;
            sqlx_cli(&["database", "drop", "-y", "-f"])?;
            seed_all().await?;
            pull().await
        }
        "db:migrate" => {
            sqlx_cli(&["migrate", "run"])?;
            pull().await
        }
        "db:migrate:undo" => {
            sqlx_cli(&["migrate", "revert"])?;
            pull().await
        }
        "db:migrate:status" => sqlx_cli(&["migrate", "info"]),
        "db:pull" => pull().await,
        "db:seed:all" => seed_all().await,
        "model:generate" => model(&name()?, args.get(2..).unwrap_or_default()),
        "controller:generate" => controller(&name()?),
        "seed:generate" => seed_generate(&name()?),
        _ => Err(
            "comandos: db:create, db:drop, db:reset, db:migrate, db:migrate:undo, \
             db:migrate:status, db:pull [--check], db:seed:all, model:generate, \
             controller:generate, seed:generate"
                .into(),
        ),
    }
}