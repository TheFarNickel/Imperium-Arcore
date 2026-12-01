fn print_banner() {
    println!("\x1b[1;36m     ◢▲◣      ██╗███╗   ███╗   ██████╗ ██████╗ ██████╗ ███████╗ ");
    println!("    ◢◤█◥◣     ██║████╗ ████║  ██╔════╝██╔═══██╗██╔══██╗██╔════╝ ");
    println!("   ◢◤ █ ◥◣    ██║██╔████╔██║  ██║     ██║   ██║██████╔╝█████╗   ");
    println!("  ◢◤  ◈  ◥◣   ██║██║╚██╔╝██║  ██║     ██║   ██║██╔══██╗██╔══╝   ");
    println!(" ◢◤━━━┻━━━◥◣  ██║██║ ╚═╝ ██║██╗╚██████╗╚██████╔╝██║  ██║███████╗");
    println!("◢◤         ◥◣ ╚═╝╚═╝     ╚═╝╚═╝ ╚═════╝ ╚═════╝ ╚═╝  ╚═╝╚══════╝\x1b[0m");
    println!(
        "\x1b[1;35m                 I M P E R I U M   A R C O R E  v{}\x1b[0m",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() -> std::io::Result<()> {
    if std::env::args()
        .skip(1)
        .any(|a| a == "--version" || a == "-V" || a == "--banner")
    {
        print_banner();
        return Ok(());
    }
    imperium_arcore::tui::run_tui()
}
