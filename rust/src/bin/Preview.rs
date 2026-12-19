fn main() {
    if let Err(e) = router::cli::main(true) {
        eprintln!("{e:#}");
        std::process::exit(2);
    }
}
