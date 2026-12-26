fn main() -> std::process::ExitCode {
    gpu_bench::cli::main(std::env::args().skip(1))
}
