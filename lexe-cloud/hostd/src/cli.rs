//! hostd's command line.

use std::{net::SocketAddr, path::PathBuf};

use clap::{Parser, ValueEnum};
use lexe_cloud_core::hostd_api::ContainerService;

#[derive(Parser)]
#[command(version, about = "lexe.cloud host daemon")]
pub struct Args {
    /// Where the evidence comes from. `none` serves fake evidence, for
    /// development off a TEE.
    #[arg(long, value_enum)]
    pub platform: PlatformArg,
    /// PEM bundle of the Azure vTPM CA certificates: the root and the
    /// intermediates above the vTPM's AK certificate.
    #[arg(long, required_if_eq("platform", "azure-cvm"))]
    pub azure_vtpm_ca: Option<PathBuf>,
    /// The release the host runs, as JSON. The image's Nix module writes it.
    #[arg(long, default_value = "/etc/lexe-cloud/release.json")]
    pub release_file: PathBuf,
    /// The socket address of the attested TLS endpoint.
    #[arg(long, default_value = "0.0.0.0:7443")]
    pub listen: SocketAddr,
    /// A slot: a place for a container, which the host declares. Repeated for
    /// each.
    #[arg(long = "slot")]
    pub slots: Vec<String>,
    /// A slot for a home awake without its desktop, which is its container
    /// service alone. Repeated for each.
    #[arg(long = "service-only-slot")]
    pub service_only_slots: Vec<String>,
    /// The directory of attached data disks, one entry per disk.
    #[arg(long, default_value = "/dev/disk/azure/scsi1")]
    pub data_disks: PathBuf,
    /// The control plane's bearer token, which listing and sleeping containers
    /// take. Without it, an Azure host reads it from its user data; without
    /// either, nothing may list or sleep containers.
    #[arg(long)]
    pub control_token_file: Option<PathBuf>,
    /// With `--platform none`: the VNC server that every container's desktop
    /// shows.
    #[arg(long, default_value = "127.0.0.1:5901")]
    pub fake_desktop: SocketAddr,
    /// With `--platform none`: the sound encoder that every container's
    /// desktop plays.
    #[arg(long, default_value = "127.0.0.1:5902")]
    pub fake_audio: SocketAddr,
    /// With `--platform none`: the browser service that every container's
    /// desktop runs.
    #[arg(long, default_value = "127.0.0.1:5903")]
    pub fake_browser: SocketAddr,
    /// A container service the host has, by name, whose unit is
    /// `lexe-cloud-service-<name>@<slot>.service`. Repeated for each. With
    /// `--platform none`, it is `<name>=<command>`, and hostd runs the
    /// command with `sh -c` as the service.
    #[arg(long = "service", value_parser = parse_service)]
    pub services: Vec<(String, Option<String>)>,
    /// A container service, one of `--service`'s, that a home awake without
    /// its desktop may run in a `--service-only-slot`. Repeated for each.
    #[arg(long = "service-only-service")]
    pub service_only_services: Vec<String>,
    /// A `TargetPolicy` as JSON, which the image's Nix module writes. With
    /// it, the host runs the KMS, which releases cached keys only to
    /// hosts that pass the policy. `{"kind": "fake"}` is for
    /// `--platform none` only.
    #[arg(long)]
    pub key_service: Option<PathBuf>,
    /// The most owners the KMS holds at once, with a cached key or
    /// only records of one.
    #[arg(long, default_value_t = 4096, requires = "key_service")]
    pub max_deposits: usize,
    /// How many days the KMS holds a cached key before it drops it.
    #[arg(long, default_value_t = 30, requires = "key_service")]
    pub deposit_days: u64,
}

#[derive(Copy, Clone, ValueEnum)]
pub enum PlatformArg {
    AzureCvm,
    None,
}

/// Parses `--service <name>[=<command>]`, checking the name as a
/// [`ContainerService`] does.
fn parse_service(arg: &str) -> anyhow::Result<(String, Option<String>)> {
    let (name, command) = match arg.split_once('=') {
        Some((name, command)) => (name, Some(command.to_owned())),
        None => (arg, None),
    };
    ContainerService::new(name.to_owned(), serde_json::Value::Null)?;
    Ok((name.to_owned(), command))
}
