use std::fmt;
use std::sync::LazyLock;

use input_core::ExecutionClient;
use input_stateless::{PrebuiltGuest, StatelessClient};

use crate::prebuilt::PREBUILT;

/// Execution clients: one variant per client with code of its own, and
/// [`Client::Prebuilt`] for every prebuilt-ELF client (data, in
/// [`PREBUILT`]). To add one, see `docs/adding-a-client.md`.
#[derive(Clone, Copy)]
pub enum Client {
    #[cfg(feature = "reth")]
    Reth,
    #[cfg(feature = "ethrex")]
    Ethrex,
    #[cfg(feature = "ziskethone")]
    ZiskEthOne,
    Prebuilt(&'static PrebuiltGuest),
}

impl Client {
    /// Every client this build has, in `--client` order.
    pub fn all() -> &'static [Client] {
        static ALL: LazyLock<Vec<Client>> = LazyLock::new(|| {
            let mut all = vec![
                #[cfg(feature = "reth")]
                Client::Reth,
                #[cfg(feature = "ethrex")]
                Client::Ethrex,
                #[cfg(feature = "ziskethone")]
                Client::ZiskEthOne,
            ];
            all.extend(PREBUILT.iter().map(Client::Prebuilt));
            all
        });
        &ALL
    }

    /// The `--client` value.
    pub fn name(&self) -> &'static str {
        match self {
            #[cfg(feature = "reth")]
            Client::Reth => "reth",
            #[cfg(feature = "ethrex")]
            Client::Ethrex => "ethrex",
            #[cfg(feature = "ziskethone")]
            Client::ZiskEthOne => "ziskethone",
            Client::Prebuilt(guest) => guest.name,
        }
    }
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(feature = "cli")]
impl clap::ValueEnum for Client {
    fn value_variants<'a>() -> &'a [Self] {
        Client::all()
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        Some(clap::builder::PossibleValue::new(self.name()))
    }
}

pub fn create_client(client: Client) -> Box<dyn ExecutionClient> {
    match client {
        #[cfg(feature = "reth")]
        Client::Reth => Box::new(input_reth::RethClient::default()),
        #[cfg(feature = "ethrex")]
        Client::Ethrex => Box::new(input_ethrex::EthrexClient::default()),
        #[cfg(feature = "ziskethone")]
        Client::ZiskEthOne => Box::new(input_ziskethone::ZiskEthOneClient),
        Client::Prebuilt(guest) => Box::new(StatelessClient(guest)),
    }
}

/// One line per client this build has: `name format hints prebuilt`, with
/// `hints` and `prebuilt` as `yes`/`no`. CI scripts read it instead of keeping
/// their own client lists.
pub fn list_clients() -> String {
    let yes_no = |b: bool| if b { "yes" } else { "no" };
    Client::all()
        .iter()
        .map(|&client| {
            let c = create_client(client);
            format!(
                "{} {} {} {}\n",
                client.name(),
                c.input_format(),
                yes_no(c.emits_hints()),
                yes_no(matches!(client, Client::Prebuilt(_))),
            )
        })
        .collect()
}
