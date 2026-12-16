use crate::state::AppState;
use axum::Router;
use colored::Colorize;

include!(concat!(env!("OUT_DIR"), "/routes.rs"));

pub fn print() {
    #[cfg(windows)]
    let _ = colored::control::set_virtual_terminal(true);

    println!("\n{}", "Rutas creadas:".bold());
    for (method, url, mws) in ROUTES {
        let guard = if mws.is_empty() {
            "público".yellow()
        } else {
            mws.cyan()
        };
        println!("  {} {url:<40} {guard}", format!("{method:<6}").green());
    }
    println!("Total: {}\n", ROUTES.len());
}
