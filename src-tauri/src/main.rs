// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some(gitberserker_lib::GIT_CREDENTIAL_ARG) {
        std::process::exit(gitberserker_lib::git_credential(&args[1..]));
    }
    gitberserker_lib::run()
}
