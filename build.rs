use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("falta una carpeta en src") {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out)
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path)
        }
    }
    out.sort();
}

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let (mut mods, mut routes, mut table) = (String::new(), String::new(), String::new());

    // Modelos: cada archivo de src/models (menos mod.rs) se declara solo
    let mut files = Vec::new();
    rust_files(&root.join("src/models"), &mut files);
    let mut models = String::new();
    for path in files {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        if name == "mod" {
            continue;
        }
        models += &format!(
            "#[path = {:?}]\npub mod {name};\n",
            path.display().to_string()
        );
    }
    fs::write(out.join("models.rs"), models).unwrap();

    // Middlewares: la inicial del archivo es su letra
    let mut mws = BTreeMap::new();
    let mut files = Vec::new();
    rust_files(&root.join("src/middlewares"), &mut files);
    for path in files {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let letter = name.chars().next().unwrap();
        if mws.insert(letter, name.clone()).is_some() {
            panic!("dos middlewares empiezan con '{letter}'");
        }
        mods += &format!(
            "#[path = {:?}]\nmod m_{name};\n",
            path.display().to_string()
        );
    }

    // Controladores
    let base = root.join("src/controllers");
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    rust_files(&base, &mut files);
    for path in files {
        let rel = path
            .strip_prefix(&base)
            .unwrap()
            .with_extension("")
            .to_string_lossy()
            .replace('\\', "/");
        let module = format!("c_{}", rel.replace(['/', '-'], "_"));
        mods += &format!(
            "#[path = {:?}]\nmod {module};\n",
            path.display().to_string()
        );

        for line in fs::read_to_string(&path).unwrap().lines() {
            let Some(rest) = line.strip_prefix("pub async fn ") else {
                continue;
            };
            let func = rest.split(['(', '<']).next().unwrap();
            let (prefix, action) = func
                .split_once('_')
                .unwrap_or_else(|| panic!("{rel}: {func} no tiene prefijo"));
            let (name, method, id) = match action.rsplit_once('_') {
                Some((n, "post")) => (n, "post", ""),
                Some((n, "all")) => (n, "get", ""),
                Some((n, m @ ("get" | "put" | "patch" | "delete"))) => (n, m, "/{id}"),
                _ => (action, "get", ""),
            };
            let url = format!("/api/{rel}/{name}{id}");
            assert!(
                seen.insert(format!("{method} {url}")),
                "ruta duplicada: {method} {url}"
            );

            let mut names = Vec::new();
            if prefix != "pub" {
                let mut used = HashSet::new();
                for letter in prefix.chars() {
                    assert!(used.insert(letter), "{func}: letra repetida '{letter}'");
                    let mw = mws
                        .get(&letter)
                        .unwrap_or_else(|| panic!("{func}: no hay middleware '{letter}'"));
                    names.push(mw.clone());
                }
            }

            let mut handler = format!("axum::routing::{method}({module}::{func})");
            // La última capa corre primero, por eso se agregan al revés
            for mw in names.iter().rev() {
                handler += &format!(
                    ".route_layer(axum::middleware::from_fn_with_state(state.clone(), m_{mw}::handle))"
                );
            }
            routes += &format!(".route({url:?}, {handler})\n");
            table += &format!(
                "({:?}, {url:?}, {:?}),\n",
                method.to_uppercase(),
                names.join(" -> ")
            );
        }
    }

    let code = format!(
        "{mods}\npub const ROUTES: &[(&str, &str, &str)] = &[\n{table}];\n\
         pub fn router(state: AppState) -> Router<AppState> {{\nRouter::new()\n{routes}}}\n"
    );
    fs::write(out.join("routes.rs"), code).unwrap();
    for dir in ["src/controllers", "src/middlewares", "src/models", "migrations"] {
        println!("cargo:rerun-if-changed={dir}");
    }
}