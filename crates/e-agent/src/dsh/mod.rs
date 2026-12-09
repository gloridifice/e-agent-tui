use anyhow::{bail, Context};

pub mod path_completion;
pub mod preview_resolver;

pub(crate) const DEFAULT_URL: &str = "ws://127.0.0.1:3080/dsh-tui";

#[derive(Debug, PartialEq, Eq)]
enum Maintenance {
    Setup,
    Clean,
}

fn parse_maintenance(mut args: impl Iterator<Item = String>) -> anyhow::Result<Maintenance> {
    let command = args
        .next()
        .context("expected `e dsh setup` or `e dsh clean`")?;
    let action = match command.as_str() {
        "setup" => Maintenance::Setup,
        "clean" => Maintenance::Clean,
        _ => bail!("Unknown maintenance command `{command}`. Use `e dsh setup` or `e dsh clean`."),
    };
    if args.next().is_some() {
        bail!("`e dsh {command}` takes no arguments");
    }
    Ok(action)
}

pub(crate) fn maintenance(args: impl Iterator<Item = String>) -> anyhow::Result<()> {
    match parse_maintenance(args)? {
        Maintenance::Setup => run_setup(),
        Maintenance::Clean => run_clean(),
    }
}

pub(crate) fn parse_url(args: Vec<String>) -> anyhow::Result<String> {
    let value = match args.as_slice() {
        [] => DEFAULT_URL,
        [url] => url,
        [flag, url] if flag == "--url" => url,
        _ => bail!("expected `--url <ws-url>`; native session selectors are not supported"),
    };
    if !matches!(
        url::Url::parse(value)
            .map(|url| url.scheme().to_owned())
            .as_deref(),
        Ok("ws" | "wss")
    ) {
        bail!("DSH requires a valid WebSocket URL");
    }
    Ok(value.to_owned())
}

fn run_setup() -> anyhow::Result<()> {
    let home = e_server::composition::dsh::launcher::dsh_home();
    e_server::composition::dsh::setup::run_setup(&home).map_err(|error| anyhow::anyhow!("{error}"))
}

fn run_clean() -> anyhow::Result<()> {
    let home = e_server::composition::dsh::launcher::dsh_home();
    let path = e_server::composition::dsh::launcher::lock_path(&home);
    match e_server::composition::dsh::launcher::clean(&home)? {
        e_server::composition::dsh::launcher::CleanOutcome::NothingToClean => {
            println!("Nothing to clean.")
        }
        e_server::composition::dsh::launcher::CleanOutcome::RemovedStaleLock { pid } => match pid {
            Some(pid) => println!(
                "Removed stale lock for managed DSH process {pid}: {}",
                path.display()
            ),
            None => println!("Removed stale lock: {}", path.display()),
        },
        e_server::composition::dsh::launcher::CleanOutcome::StoppedManagedService { pid } => {
            println!(
                "Stopped managed DSH process {pid} and removed lock: {}",
                path.display()
            )
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args<'a>(items: &'a [&'a str]) -> impl Iterator<Item = String> + 'a {
        items.iter().map(|s| s.to_string())
    }

    #[test]
    fn cli_separates_maintenance_and_rejects_native_resume() {
        assert_eq!(
            parse_maintenance(args(&["setup"])).unwrap(),
            Maintenance::Setup
        );
        assert_eq!(
            parse_maintenance(args(&["clean"])).unwrap(),
            Maintenance::Clean
        );
        assert_eq!(parse_url(vec![]).unwrap(), DEFAULT_URL);
        assert_eq!(
            parse_url(args(&["ws://host/dsh-tui"]).collect()).unwrap(),
            "ws://host/dsh-tui"
        );
        assert!(parse_url(args(&["ws://host/dsh-tui", "sess-1"]).collect()).is_err());
    }

    #[test]
    fn cli_rejects_install_and_maintenance_command_arguments() {
        let install = parse_maintenance(args(&["install"]))
            .unwrap_err()
            .to_string();
        assert!(install.contains("`e dsh setup`"), "{install}");
        assert!(install.contains("install"));

        let extra = parse_maintenance(args(&["setup", "extra"]))
            .unwrap_err()
            .to_string();
        assert!(extra.contains("`e dsh setup`"));
        assert!(extra.contains("no arguments"));
    }
}
