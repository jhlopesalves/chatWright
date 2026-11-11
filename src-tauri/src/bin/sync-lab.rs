fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 3 {
        eprintln!("Usage: sync-lab SYNTHETIC_ROOT seed|append-ubuntu|append-android|sync|sync-offline|inspect");
        std::process::exit(2);
    }
    match personal_chat_lib::sync_experiment::cli(
        std::path::Path::new(&args[1]),
        &args[2].to_string_lossy(),
    ) {
        Ok(result) => println!("{}", serde_json::to_string_pretty(&result).unwrap()),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
