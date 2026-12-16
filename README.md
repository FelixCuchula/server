# svr — API en Rust (Axum + SQLx + PostgreSQL)

Backend con arquitectura tipo MVC ligera, generación de código asistida y una
herramienta de línea de comandos (`ormfe`) para gestionar base de datos,
migraciones, seeders y modelos.

---

## Índice

1. [Requisitos](#1-requisitos)
2. [Instalación paso a paso](#2-instalación-paso-a-paso)
3. [Configuración](#3-configuración)
4. [Verificar que todo funciona](#4-verificar-que-todo-funciona)
5. [Comandos del tool (`cargo ormfe`)](#5-comandos-del-tool-cargo-ormfe)
6. [Arrancar el servidor](#6-arrancar-el-servidor)
7. [Rutas de la API](#7-rutas-de-la-api)
8. [Probar la API (paso a paso)](#8-probar-la-api-paso-a-paso)
9. [Flujo típico de trabajo](#9-flujo-típico-de-trabajo)
10. [Estructura del proyecto](#10-estructura-del-proyecto)
11. [Reglas de oro](#11-reglas-de-oro)
12. [CI / verificación de modelos](#12-ci--verificación-de-modelos)
13. [Troubleshooting](#13-troubleshooting)
14. [Chuleta rápida](#14-chuleta-rápida)
15. [Licencia](#15-licencia)

---

## 1. Requisitos

### Software

| Herramienta | Versión mínima | Notas |
|---|---|---|
| Rust / Cargo | 1.75+ | Edición 2021 |
| PostgreSQL | 14+ | Recomendado 16+. Para `uuidv7()` necesitas PG 18; si no, usa `gen_random_uuid()` vía `UUID_FN` |
| sqlx-cli | 0.8+ | Con features `postgres,sqlx-toml` |
| Git | cualquiera | Para clonar el repo |

### Instalar sqlx-cli

```bash
cargo install sqlx-cli --no-default-features --features postgres,sqlx-toml
```

Verifica:

```bash
sqlx --version
```

### Dependencias del proyecto

Ya declaradas en `Cargo.toml`:

- `axum` — servidor HTTP
- `sqlx` — acceso a PostgreSQL (runtime tokio, features postgres, uuid, chrono, rust_decimal, json)
- `tokio` — runtime async
- `argon2` — hashing de contraseñas (formato PHC)
- `dotenvy` — carga de `.env`
- `uuid` — UUIDs
- `serde` / `serde_json` — serialización
- `chrono` — fechas/horas
- `rust_decimal` — decimales exactos (si usas `decimal`)
- `tracing` / `tracing-subscriber` — logs

---

## 2. Instalación paso a paso

### Paso 1 — Clonar el repositorio

```bash
git clone <url-del-repo> svr
cd svr
```

### Paso 2 — Verificar el alias de Cargo

Debe existir `.cargo/config.toml` en la **raíz del proyecto** (donde está el
`Cargo.toml`). Contenido:

```toml
[alias]
ormfe = "run --bin cli --"
```

> **Importante**: el binario del tool se llama `cli` (definido en
> `Cargo.toml` con `[[bin]] name = "cli"` o como `src/bin/cli.rs`). Si el
> nombre cambia, ajusta el alias. El binario del servidor se llama `svr`.

Si el archivo no existe, créalo:

```bash
mkdir -p .cargo
```

Y escribe el contenido anterior.

### Paso 3 — Crear el `.env`

Copia el ejemplo (si existe) o créalo a mano:

```bash
cp .env.example .env
```

Edita `.env` con tus valores reales (ver [Configuración](#3-configuración)).

### Paso 4 — Asegurarte de que PostgreSQL está corriendo

```bash
# Linux / macOS
pg_isready

# Windows (PowerShell)
pg_isready
```

Si no está corriendo:

```bash
# Linux (systemd)
sudo systemctl start postgresql

# macOS (Homebrew)
brew services start postgresql@16

# Windows (servicio)
net start postgresql-x64-16
```

### Paso 5 — Compilar

```bash
cargo build
```

La primera vez descarga y compila dependencias (puede tardar varios minutos).
Al terminar deben existir dos binarios en `target/debug/` (o
`C:\cargo-target\svr\debug\` si tienes `CARGO_TARGET_DIR` configurado):

- `cli` (o `cli.exe` en Windows) — el tool `ormfe`
- `svr` (o `svr.exe`) — el servidor

Verifica:

```bash
cargo build --bin cli
cargo build --bin svr
```

### Paso 6 — Crear la base de datos

```bash
cargo ormfe db:create
```

Si la BD ya existe, no hace nada (no es error).

### Paso 7 — Aplicar migraciones

```bash
cargo ormfe db:migrate
```

Esto:
1. Ejecuta `sqlx migrate run` (aplica las migraciones pendientes en `migrations/`).
2. Ejecuta `db:pull` (introspecciona la BD y regenera `src/models/*.rs`).

Salida esperada:

```
Applied 20261214224112/migrate tabla users (3.5ms)
Applied 20261215013201/migrate roles sessions (9.6ms)
sin cambios src/models/user.rs
```

### Paso 8 — Sembrar datos iniciales

```bash
cargo ormfe db:seed:all
```

Ejecuta los archivos `.sql` de `seeders/` en orden alfabético (el prefijo
numérico define el orden). Cada seeder se registra en la tabla `seeds` para no
re-ejecutarse.

Salida esperada:

```
sembrado 1797298158_users.sql
sembrado 1797298438_roles.sql
```

> Si algún seeder contiene `__PASSWORD_HASH__`, se sustituye por un hash
> Argon2 real usando `SEED_PASSWORD` del `.env`. El hash se calcula una sola
> vez por ejecución de `db:seed:all`.

### Paso 9 — Arrancar el servidor

```bash
cargo run
```

Salida esperada:

```
✅ Base de datos conectada: dblogin
⚙️  Modo: DESARROLLO

Rutas creadas:
  POST   /api/auth/login                          público
  GET    /api/auth/me                             auth
  POST   /api/auth/logout                         público
  POST   /api/auth/logoutall                      auth
  POST   /api/auth/changepassword                 auth
  POST   /api/usuarios/register                   público
  GET    /api/usuarios/total                      auth -> role
  GET    /api/usuarios/lista                      auth -> role
  GET    /api/usuarios/usuario/{id}               auth
  POST   /api/usuarios/usuario                    auth -> role
Total: 10

🚀 Servidor en http://localhost:8080
```

¡Listo! La API está escuchando en `http://localhost:8080`.

---

## 3. Configuración

### Variables de entorno (`.env`)

| Variable | Obligatoria | Por defecto | Descripción |
|---|---|---|---|
| `DATABASE_URL` | **Sí** | — | Cadena de conexión PostgreSQL. Formato: `postgres://usuario:contraseña@host:puerto/basedatos` |
| `APP_ENV` | No | `development` | `development` o `production`. En producción se bloquean `db:drop` y `db:reset`. También se reconoce `prod` |
| `UUID_FN` | No | `uuidv7()` | Función SQL para el `id` por defecto en `model:generate`. Usa `gen_random_uuid()` si tu PostgreSQL es < 18 |
| `SEED_PASSWORD` | Solo si usas seeders con `__PASSWORD_HASH__` | — | Contraseña en claro que se hashea con Argon2 al ejecutar `db:seed:all` |

### Ejemplo de `.env`

```env
DATABASE_URL=postgres://postgres:postgres@localhost:5432/dblogin
APP_ENV=development
UUID_FN=uuidv7()
SEED_PASSWORD=secret123
```

### Variables por binario

| Variable | `cli` (tool `ormfe`) | `svr` (servidor) |
|---|---|---|
| `DATABASE_URL` | ✅ | ✅ |
| `APP_ENV` | ✅ (bloquea destructivas) | ✅ (modo mostrado) |
| `UUID_FN` | ✅ (`model:generate`) | ❌ |
| `SEED_PASSWORD` | ✅ (`db:seed:all`) | ❌ |

Ambos binarios cargan `.env` con `dotenvy::dotenv()` al arrancar.

### Modos de ejecución

| `APP_ENV` | Modo | Efecto en el tool |
|---|---|---|
| `development` (o ausente) | Desarrollo | Todo permitido |
| `production` / `prod` | Producción | `db:drop` y `db:reset` bloqueados |

---

## 4. Verificar que todo funciona

Checklist rápido tras la instalación:

```bash
# 1. El tool responde (debe listar comandos o error de comando desconocido)
cargo ormfe

# 2. La BD está creada
cargo ormfe db:create

# 3. Las migraciones se aplican sin error
cargo ormfe db:migrate

# 4. Los seeders se ejecutan
cargo ormfe db:seed:all

# 5. Los modelos están sincronizados (exit code 0)
cargo ormfe db:pull --check

# 6. El servidor arranca y muestra las 10 rutas
cargo run
```

Si los 6 pasos salen bien, el proyecto está operativo.

---

## 5. Comandos del tool (`cargo ormfe`)

### 5.1 Base de datos

| Comando | Descripción | Destructivo | Confirmación |
|---|---|---|---|
| `cargo ormfe db:create` | Crea la BD si no existe | No | — |
| `cargo ormfe db:drop` | Borra la BD | **Sí** | Escribir `drop` |
| `cargo ormfe db:reset` | Drop + recreate + migrate + seed + pull | **Sí** | Escribir `reset` |
| `cargo ormfe db:migrate` | Aplica migraciones pendientes y ejecuta `db:pull` | No | — |
| `cargo ormfe db:migrate:undo` | Revierte la última migración y ejecuta `db:pull` | No | — |
| `cargo ormfe db:migrate:status` | Muestra el estado de las migraciones | No | — |
| `cargo ormfe db:pull` | Introspecciona la BD y regenera `src/models/*.rs` | No | — |
| `cargo ormfe db:pull --check` | Igual pero **no escribe**: falla si hay desfase (CI) | No | — |
| `cargo ormfe db:seed:all` | Ejecuta los seeders de `seeders/` en orden | No | — |

### 5.2 Generadores de código

| Comando | Qué crea |
|---|---|
| `cargo ormfe model:generate <nombre>` | Migración `create_<plural>`, `src/models/<nombre>.rs` y lo registra en `src/models/mod.rs` |
| `cargo ormfe model:generate <nombre> campo:tipo ...` | Igual, con campos tipados |
| `cargo ormfe controller:generate <nombre>` | `src/controllers/<plural>.rs` y lo registra en `src/controllers/mod.rs` |
| `cargo ormfe seed:generate <nombre>` | `seeders/<timestamp>_<nombre>.sql` vacío |

### 5.3 Tipos soportados en `model:generate`

| Tipo | SQL generado | Tipo Rust |
|---|---|---|
| `string` | `TEXT NOT NULL` | `String` |
| `int` | `INTEGER NOT NULL` | `i32` |
| `bool` | `BOOLEAN NOT NULL` | `bool` |
| `decimal` | `NUMERIC(12,2) NOT NULL` | `rust_decimal::Decimal` |
| `fecha` | `TIMESTAMPTZ DEFAULT now() NOT NULL` | `chrono::DateTime<chrono::Utc>` |
| `ref:tabla` | `UUID REFERENCES tabla(id) NOT NULL` | `Uuid` |

El campo `id: Uuid` (PK `UUID DEFAULT uuidv7()`) se añade automáticamente.

### 5.4 Ejemplos

```bash
# Crear un modelo con campos
cargo ormfe model:generate producto nombre:string precio:decimal stock:int activo:bool categoria:ref:categorias

# Generar su controlador
cargo ormfe controller:generate producto

# Crear un seeder vacío
cargo ormfe seed:generate productos
```

### 5.5 Validación de nombres

Los nombres de modelo/tabla/columna deben:

- Empezar por letra minúscula ASCII (`a-z`).
- Contener solo letras minúsculas, dígitos y `_`.

Si no, el tool falla con `nombre inválido: ...`.

### 5.6 Pluralización automática

`model:generate` usa reglas simples:

| Singular | Plural |
|---|---|
| `person` | `people` |
| `category` | `categories` |
| `status` | `statuses` |
| `user` | `users` |
| `product` | `products` |

---

## 6. Arrancar el servidor

```bash
cargo run
```

El servidor:

1. Carga `.env` (`dotenvy::dotenv()`).
2. Conecta a `DATABASE_URL`.
3. Muestra el modo (`DESARROLLO` o `PRODUCCIÓN` según `APP_ENV`).
4. Registra las rutas de `src/controllers/` y muestra el listado.
5. Escucha en `http://localhost:8080`.

Para detenerlo: `Ctrl+C`.

### Compilar en release

```bash
cargo build --release
./target/release/svr
```

---

## 7. Rutas de la API

### 7.1 Autenticación (`/api/auth`)

| Método | Ruta | Auth | Descripción |
|---|---|---|---|
| `POST` | `/api/auth/login` | público | Login; devuelve token/sesión |
| `GET` | `/api/auth/me` | auth | Datos del usuario autenticado |
| `POST` | `/api/auth/logout` | público | Cierra la sesión actual |
| `POST` | `/api/auth/logoutall` | auth | Cierra todas las sesiones del usuario |
| `POST` | `/api/auth/changepassword` | auth | Cambia la contraseña |

### 7.2 Usuarios (`/api/usuarios`)

| Método | Ruta | Auth | Descripción |
|---|---|---|---|
| `POST` | `/api/usuarios/register` | público | Registro de usuario |
| `GET` | `/api/usuarios/total` | auth + role | Total de usuarios |
| `GET` | `/api/usuarios/lista` | auth + role | Listado completo |
| `GET` | `/api/usuarios/usuario/{id}` | auth | Detalle por id |
| `POST` | `/api/usuarios/usuario` | auth + role | Crear usuario (admin) |

**Leyenda:**
- **público**: sin token.
- **auth**: requiere `Authorization: Bearer <token>`.
- **auth -> role**: requiere token válido + rol adecuado (ej. admin).

---

## 8. Probar la API (paso a paso)

### Paso 1 — Arrancar el servidor

En una terminal:

```bash
cargo run
```

Déjala abierta. Abre otra terminal para las pruebas.

### Paso 2 — Registro (si no hay usuario sembrado)

```powershell
# PowerShell
curl -X POST http://localhost:8080/api/usuarios/register `
  -H "Content-Type: application/json" `
  -d '{\"email\":\"admin@test.com\",\"password\":\"secret123\",\"nombre\":\"Admin\"}'
```

```bash
# bash / zsh
curl -X POST http://localhost:8080/api/usuarios/register \
  -H "Content-Type: application/json" \
  -d '{"email":"admin@test.com","password":"secret123","nombre":"Admin"}'
```

### Paso 3 — Login

```powershell
curl -X POST http://localhost:8080/api/auth/login `
  -H "Content-Type: application/json" `
  -d '{\"email\":\"admin@test.com\",\"password\":\"secret123\"}'
```

```bash
curl -X POST http://localhost:8080/api/auth/login \
  -H "Content-Type: application/json" \
  -d '{"email":"admin@test.com","password":"secret123"}'
```

Guarda el token devuelto:

```powershell
$token = "EL_TOKEN_DEVUELTO"
```

```bash
TOKEN="EL_TOKEN_DEVUELTO"
```

> Si los seeders ya crearon un admin, usa esas credenciales. El hash Argon2 se
> inyectó con `SEED_PASSWORD` del `.env` al ejecutar `db:seed:all`.

### Paso 4 — Endpoints autenticados

```powershell
# /me
curl http://localhost:8080/api/auth/me -H "Authorization: Bearer $token"

# lista (requiere role)
curl http://localhost:8080/api/usuarios/lista -H "Authorization: Bearer $token"

# total (requiere role)
curl http://localhost:8080/api/usuarios/total -H "Authorization: Bearer $token"

# detalle
curl http://localhost:8080/api/usuarios/usuario/<uuid> -H "Authorization: Bearer $token"
```

```bash
curl http://localhost:8080/api/auth/me -H "Authorization: Bearer $TOKEN"
curl http://localhost:8080/api/usuarios/lista -H "Authorization: Bearer $TOKEN"
```

### Paso 5 — Logout

```powershell
curl -X POST http://localhost:8080/api/auth/logout -H "Authorization: Bearer $token"
curl -X POST http://localhost:8080/api/auth/logoutall -H "Authorization: Bearer $token"
```

### Con Postman / Insomnia / Bruno

1. Crea una colección.
2. `POST /api/usuarios/register` → crea usuario.
3. `POST /api/auth/login` → guarda el token en variable de entorno
   (`{{token}}`).
4. Resto de endpoints con header `Authorization: Bearer {{token}}`.

---

## 9. Flujo típico de trabajo

### 9.1 Primer arranque (resumen)

```bash
cargo ormfe db:create
cargo ormfe db:migrate
cargo ormfe db:seed:all
cargo run
```

### 9.2 Añadir una entidad nueva

```bash
# 1. Generar modelo + migración + registro en mod.rs
cargo ormfe model:generate producto nombre:string precio:decimal stock:int

# 2. Aplicar la migración y sincronizar modelos
cargo ormfe db:migrate

# 3. Generar controlador
cargo ormfe controller:generate producto

# 4. (Opcional) seeder
cargo ormfe seed:generate productos
# editar seeders/<timestamp>_productos.sql
cargo ormfe db:seed:all
```

### 9.3 Reset completo (desarrollo)

```bash
cargo ormfe db:reset      # escribe 'reset' para confirmar
cargo run
```

`db:reset` hace: `database drop -y -f` → `seed_all()` (que en desarrollo usa
`database setup`: create + migrate + seed) → `db:pull`.

### 9.4 Cambios de esquema hechos a mano en la BD

```bash
cargo ormfe db:pull       # regenera modelos desde la BD
```

Solo se reescribe lo que está entre `// <columnas>` y `// </columnas>`.

### 9.5 Revertir la última migración

```bash
cargo ormfe db:migrate:undo
```

Ejecuta `sqlx migrate revert` (aplica el `.down.sql` de la última) y luego
`db:pull`.

### 9.6 Re-ejecutar un seeder concreto

La tabla `seeds` recuerda los nombres ya ejecutados. Para forzar:

```sql
DELETE FROM seeds WHERE name = '1797298158_users.sql';
```

Y luego:

```bash
cargo ormfe db:seed:all
```

### 9.7 Añadir una tabla ignorada al modelo

Si necesitas CRUD para `roles`, `sessions`, etc.:

- **Opción A**: quitar la tabla de `IGNORAR` en `src/bin/devtool.rs` y ejecutar
  `cargo ormfe db:pull`.
- **Opción B**: crear el modelo a mano en `src/models/role.rs`. `db:pull` no
  lo tocará porque la tabla sigue en `IGNORAR`.

---

## 10. Estructura del proyecto

```
svr/
├─ .cargo/
│  └─ config.toml              # alias ormfe
├─ .env                        # variables de entorno (no se versiona)
├─ .env.example                # plantilla
├─ Cargo.toml
├─ LICENSE                     # licencia MIT (ver LICENSE)
├─ migrations/                 # migraciones sqlx (NO borrar)
│  ├─ <ts>_create_users.up.sql
│  ├─ <ts>_create_users.down.sql
│  └─ ...
├─ seeders/                    # seeders SQL ordenados por prefijo
│  ├─ 1797298158_users.sql
│  └─ 1797298438_roles.sql
├─ src/
│  ├─ bin/
│  │  └─ devtool.rs            # tool (binario 'cli')
│  ├─ models/
│  │  ├─ mod.rs
│  │  └─ user.rs               # generado/actualizado por db:pull
│  ├─ controllers/
│  │  ├─ mod.rs
│  │  └─ ...
│  ├─ state.rs                 # AppState { db: PgPool, ... }
│  └─ main.rs                  # servidor Axum (binario 'svr')
└─ README.md
```

### Notas sobre la estructura

- `migrations/` y `seeders/` son **datos del proyecto**: van en el repo.
- `.env` **no** se versiona (añádelo a `.gitignore`).
- `src/models/mod.rs` y `src/controllers/mod.rs` se actualizan solos con
  `registrar_modulo`.

---

## 11. Reglas de oro

1. **Entre `// <columnas>` y `// </columnas>` es generado.** Todo lo que
   escribas fuera de esos marcadores se conserva entre ejecuciones de
   `db:pull`. No borres los marcadores (si faltan, `db:pull` lo reporta como
   `SIN MARCADORES`).
2. **Tablas ignoradas por `db:pull`** (no generan modelo):
   `_sqlx_migrations`, `migrations`, `seeds`, `sessions`, `roles`, `user_roles`.
   Son tablas de infraestructura/seguridad que se gestionan con código propio.
3. **Columnas sensibles** (nombre contiene `password`, `token`, `secret` o
   `api_key`) se generan con `#[serde(skip_serializing)]` y
   `#[allow(dead_code)]`: se conservan en el struct para validación pero nunca
   se serializan.
4. **`APP_ENV=production`** bloquea `db:drop` y `db:reset`.
5. **`migrations/` es crítico**: va en el repo y no se borra. `seeders/` es
   recreable, pero la tabla `seeds` recuerda los nombres ya ejecutados.
6. **`seeders/` con `__PASSWORD_HASH__`**: el tool sustituye el placeholder por
   un hash Argon2 real (requiere `SEED_PASSWORD` en `.env`). El hash se calcula
   una sola vez por ejecución.
7. **`model:generate` no sobrescribe** archivos existentes. Si necesitas
   regenerar, borra primero el archivo o usa `db:pull`.
8. **Si un `mod.rs` usa `include!(...)`** (módulos generados por build.rs),
   `registrar_modulo` no añade `pub mod` para evitar "defined multiple times".
9. **`db:pull --check`** no escribe nada: solo informa y devuelve exit code ≠ 0
   si hay desfase. Ideal para CI.
10. **La `DATABASE_URL` se redacta** como `postgres://***` en cualquier
    mensaje de error del tool.

---

## 12. CI / verificación de modelos

Para pipelines, verifica que los modelos están sincronizados con la BD sin
escribir archivos:

```bash
cargo ormfe db:pull --check
```

Sale con código ≠ 0 si:

- Falta un modelo para alguna tabla (no ignorada).
- Un modelo está desactualizado respecto a la BD.
- Un modelo no tiene los marcadores `// <columnas>` … `// </columnas>`.

### Ejemplo GitHub Actions

```yaml
name: CI

on: [push, pull_request]

jobs:
  check:
    runs-on: ubuntu-latest
    services:
      postgres:
        image: postgres:16
        env:
          POSTGRES_USER: postgres
          POSTGRES_PASSWORD: postgres
          POSTGRES_DB: dblogin
        ports:
          - 5432:5432
        options: >-
          --health-cmd pg_isready
          --health-interval 10s
          --health-timeout 5s
          --health-retries 5
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - name: Instalar sqlx-cli
        run: cargo install sqlx-cli --no-default-features --features postgres,sqlx-toml
      - name: Aplicar migraciones
        run: sqlx migrate run
        env:
          DATABASE_URL: postgres://postgres:postgres@localhost:5432/dblogin
      - name: Verificar modelos sincronizados
        run: cargo ormfe db:pull --check
        env:
          DATABASE_URL: postgres://postgres:postgres@localhost:5432/dblogin
```

---

## 13. Troubleshooting

### `error: no such command: 'db:reset'`

Cargo interpreta `cargo db:reset` como un subcomando externo. Usa el alias:

```bash
cargo ormfe db:reset
```

O invoca el binario directamente:

```bash
cargo run --bin cli -- db:reset
```

Verifica que `.cargo/config.toml` existe en la raíz del proyecto.

### `no se encontró 'sqlx'`

Instala sqlx-cli:

```bash
cargo install sqlx-cli --no-default-features --features postgres,sqlx-toml
```

### `falta DATABASE_URL en .env`

Crea `.env` en la raíz con `DATABASE_URL=...`. El tool lo carga con
`dotenvy::dotenv()`.

### `missing migrations: ... was previously applied but is missing`

Borraste archivos de `migrations/` que ya estaban aplicados en la BD. No
ejecutes `db:migrate` ni `db:reset` hasta recuperarlos. Opciones:

- Restaurar los archivos desde git.
- O empezar de cero: `cargo ormfe db:drop` (confirmas `drop`), crear
  migraciones nuevas y `cargo ormfe db:migrate`.

### `relation "users" does not exist`

La BD no tiene las tablas. Ejecuta:

```bash
cargo ormfe db:migrate
```

### `SIN MARCADORES src/models/foo.rs`

El modelo no tiene `// <columnas>` … `// </columnas>`. Añádelos manualmente
alrededor de los campos generados, o borra el archivo y regenera con
`cargo ormfe db:pull`.

### `placeholder sin reemplazar __TIPO__ en ...`

Algún placeholder de la plantilla (`__TIPO__`, `__CAMPOS__`, `__TABLA__`,
`__NOMBRE__`) no se reemplazó. Es un bug del tool o una plantilla corrupta.
Revisa `MODEL` y `CONTROLLER` en `src/bin/devtool.rs`.

### `nombre inválido: Foo (usa minúsculas)`

Los nombres deben empezar por minúscula ASCII y contener solo `a-z`, `0-9`,
`_`.

### `'drop' bloqueado en producción`

`APP_ENV=production` está activo. Cambia a `development` en `.env` o elimina
la variable.

### `sqlx falló [...]: ... Connection refused`

PostgreSQL no está corriendo o `DATABASE_URL` apunta al host/puerto
equivocado. Verifica con `pg_isready`.

### `seeder X falló: ...`

El SQL del seeder tiene un error. La transacción se revierte automáticamente
y el seeder **no queda registrado** en `seeds`, así que puedes corregirlo y
volver a ejecutar `db:seed:all`.

### `ya existe: src/models/foo.rs (no se sobrescribe)`

`model:generate` no sobrescribe. Borra el archivo o usa `db:pull` para
actualizarlo.

---

## 14. Chuleta rápida

```bash
# Tool (ormfe)
cargo ormfe db:create
cargo ormfe db:drop
cargo ormfe db:reset
cargo ormfe db:migrate
cargo ormfe db:migrate:undo
cargo ormfe db:migrate:status
cargo ormfe db:pull
cargo ormfe db:pull --check
cargo ormfe db:seed:all
cargo ormfe model:generate <nombre> [campo:tipo ...]
cargo ormfe controller:generate <nombre>
cargo ormfe seed:generate <nombre>

# Servidor
cargo run

# sqlx directo (si lo necesitas)
sqlx migrate add <nombre>
sqlx migrate info
```

### Flujo mínimo desde cero

```bash
cargo ormfe db:create
cargo ormfe db:migrate
cargo ormfe db:seed:all
cargo run
```

### Flujo para añadir entidad

```bash
cargo ormfe model:generate producto nombre:string precio:decimal
cargo ormfe db:migrate
cargo ormfe controller:generate producto
```

---

## 15. Licencia

Este proyecto se distribuye bajo la **licencia MIT**. Los términos completos
están en el archivo [`LICENSE`](./LICENSE).

Resumen:

- ✅ Uso personal, educativo, investigación, comercial y en producción: **libre**.
- ✅ Puedes usar, copiar, modificar, fusionar, publicar, distribuir,
  sublicenciar y/o vender copias del Software.
- 📄 Única obligación: incluir el aviso de copyright y el texto de la licencia
  en todas las copias o partes sustanciales del Software.
- ⚠️ El Software se entrega **"TAL CUAL"**, sin garantías de ningún tipo.

> MIT es una licencia de código abierto aprobada por la OSI. GitHub la
> detectará automáticamente como "MIT License".

Copyright (c) 2026 Felix Remigio Cuchula Asto

---

## Contribuir

1. Crea una rama: `git checkout -b feature/nombre`
2. Haz cambios y verifica:
   ```bash
   cargo ormfe db:pull --check
   cargo build
   ```
3. Commit y push.
4. Abre un Pull Request.

---

## Notas finales

- El binario del tool se llama `cli` y el del servidor `svr`. Ambos viven en
  `src/bin/` o se declaran en `Cargo.toml`.
- La salida del servidor al arrancar enumera las rutas registradas; si añades
  controladores nuevos, deberían aparecer ahí.
- Los mensajes del tool están en español; los errores de sqlx se propagan tal
  cual (con la `DATABASE_URL` redactada como `postgres://***`).