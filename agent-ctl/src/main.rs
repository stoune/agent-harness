fn main() {
    let code = agent_ctl::cli::run_from_args(std::env::args());
    std::process::exit(code);
}
