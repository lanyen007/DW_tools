mod admin;
mod app;
mod archive;
mod catalog;
mod console;
mod download;
mod ftp;
mod fuji_old;
mod ipv4;
mod logger;
mod matching;
mod manifest;
mod model_maps;
mod paths;
mod prepare;
mod print;
mod scan;
mod smb;
mod snmp;

fn main() {
    console::setup();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--self-test") {
        if let Err(e) = app::self_test() {
            console::err(&e);
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--print-menu") {
        print!("{}", app::print_menu_text());
        return;
    }
    if args.iter().any(|a| a == "--ci-missing") {
        if let Err(e) = app::ci_missing_check() {
            console::err(&e);
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--prepare-catalogs") {
        paths::ensure_data_layout();
        if let Err(e) = catalog::write_embedded_catalogs(&paths::data_dir().join("drivers/catalogs")) {
            console::err(&e);
            std::process::exit(1);
        }
        println!("CATALOGS_OK");
        return;
    }
    app::run_menu();
}
