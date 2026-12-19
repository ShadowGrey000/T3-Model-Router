fn main() {
    if let Err(e) = router::cli::main(false) {
        eprintln!("{e:#}");
        std::process::exit(2);
    }
}
