#![allow(clippy::unwrap_used, dead_code)]
//! Fixtures shared by the backend tests: a fake Steam with the standard games, a service whose
//! machine actions and downloads are fakes, and a backend over it.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fgsa_backend::{Backend, MemorySink};
use fgsa_core::gpu::{Gfx, Gpu, Vendor};
use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_mako::install::CommandSpec;
use fgsa_service::launch_apply::SystemActions;
use fgsa_service::mako_ops::MakoBackends;
use fgsa_service::scaler_ops::ScalerBackends;
use fgsa_service::{Service, ServiceEnv};
use fgsa_steam::cef::CefError;
use fgsa_steam::client::ClientError;
use fgsa_testkit::steam::FakeSteam;
use fgsa_testkit::{TestDir, mkdir, write};
use fgsa_updater::fetch::FetchError;
use serde_json::{Value, json};

pub const USER: u32 = 12345;

/// No Steam client, no program starts; remembers what it was asked.
#[derive(Default)]
pub struct Actions {
    pub calls: Mutex<Vec<String>>,
}

impl SystemActions for Actions {
    fn cef_available(&self) -> bool {
        false
    }
    fn cef_get_launch_options(&self, _: &[u32]) -> Result<BTreeMap<u32, String>, CefError> {
        Ok(BTreeMap::new())
    }
    fn cef_set_launch_options(&self, _: u32, _: &str) -> Result<(), CefError> {
        Ok(())
    }
    fn shutdown_steam(&self) -> Result<bool, ClientError> {
        self.calls.lock().unwrap().push("shutdown".into());
        Ok(false)
    }
    fn start_steam(&self) -> Result<(), ClientError> {
        self.calls.lock().unwrap().push("start".into());
        Ok(())
    }
    fn launch_steam_game(&self, game_id: u64) -> Result<(), ClientError> {
        self.calls.lock().unwrap().push(format!("launch {game_id}"));
        Ok(())
    }
    fn spawn(&self, _: &[String]) -> Result<(), HostError> {
        Ok(())
    }
}

pub fn rx7900() -> Gpu {
    Gpu::new(Vendor::Amd, 0x744c, Some(Gfx::new(11, 0, 0)))
}

pub struct Fx {
    pub dir: TestDir,
    pub env: ServiceEnv,
    pub actions: Arc<Actions>,
}

impl Fx {
    /// Steam with games 100 (FSR), 200 (DLSS, anti-cheat, launch options) and 300 (plain).
    pub fn new() -> Self {
        let dir = TestDir::new();
        let env = ServiceEnv::under(dir.path());
        mkdir(&env.home);
        let steam = FakeSteam::standard(env.home.join(".local/share/Steam"));
        steam.build();
        Self {
            dir,
            env,
            actions: Arc::default(),
        }
    }

    /// A machine whose Steam is the given fake instead of the standard one (nothing else is
    /// written; add Heroic, MAKO and HelixSR trees with their own helpers).
    pub fn with_steam(steam: impl FnOnce(PathBuf) -> FakeSteam) -> Self {
        let dir = TestDir::new();
        let env = ServiceEnv::under(dir.path());
        mkdir(&env.home);
        steam(env.home.join(".local/share/Steam")).build();
        Self {
            dir,
            env,
            actions: Arc::default(),
        }
    }

    pub fn steam_root(&self) -> PathBuf {
        self.env.home.join(".local/share/Steam")
    }

    pub fn localconfig(&self) -> String {
        fs::read_to_string(
            self.steam_root()
                .join(format!("userdata/{USER}/config/localconfig.vdf")),
        )
        .unwrap_or_default()
    }

    /// Scaler backends that fetch and download nothing.
    pub fn offline_backends(&self) -> ScalerBackends {
        let mut backends = ScalerBackends::system(&self.env);
        backends.gpus = Some(vec![rx7900()]);
        backends.fetcher = Arc::new(|_: &str| Err(FetchError::Http("offline".into())));
        backends.opener = Arc::new(|_: &str| -> Result<Box<dyn Read>, FetchError> {
            Err(FetchError::Http("offline".into()))
        });
        backends
    }

    /// MAKO programs and downloads that do nothing and find nothing.
    pub fn quiet_mako_backends(&self) -> MakoBackends {
        MakoBackends {
            installer: Arc::new(|_: &CommandSpec| -> Result<CommandOutput, HostError> {
                Err(HostError::EmptyCommand)
            }),
            validator: Arc::new(|_: &[String]| -> Result<CommandOutput, HostError> {
                Err(HostError::EmptyCommand)
            }),
            opener: Arc::new(|_: &str| -> Result<Box<dyn Read>, FetchError> {
                Err(FetchError::Http("offline".into()))
            }),
        }
    }

    /// Like [`Fx::quiet_mako_backends`], but `mako-cli` accepts every configuration it is asked
    /// to validate (what a real, working MAKO does for a valid profile).
    pub fn accepting_mako_backends(&self) -> MakoBackends {
        MakoBackends {
            validator: Arc::new(|_: &[String]| -> Result<CommandOutput, HostError> {
                Ok(CommandOutput {
                    code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                })
            }),
            ..self.quiet_mako_backends()
        }
    }

    pub fn service(&self) -> Service {
        let mut service = Service::open(self.env.clone()).unwrap();
        service.set_actions(self.actions.clone());
        service.set_scaler_backends(self.offline_backends());
        service.set_mako_backends(self.quiet_mako_backends());
        service
    }

    pub fn backend(&self) -> (Backend, Arc<MemorySink>) {
        let sink = Arc::new(MemorySink::new());
        (Backend::new(self.service(), sink.clone()), sink)
    }

    /// Like [`Fx::backend`] with the scan already done.
    pub fn scanned(&self) -> (Backend, Arc<MemorySink>) {
        let (backend, sink) = self.backend();
        backend
            .call("games.scan", json!({ "task_id": "setup" }))
            .unwrap();
        sink.take();
        (backend, sink)
    }

    /// A running Steam client without a reachable CEF port.
    pub fn steam_process(&self) {
        let dir = self.env.proc_root.join("100");
        write(dir.join("comm"), "steam\n");
        symlink(
            "/home/u/.local/share/Steam/ubuntu12_32/steam",
            dir.join("exe"),
        )
        .unwrap();
    }

    /// A process of a Steam game.
    pub fn running(&self, app: u32) {
        let dir = self.env.proc_root.join("4242");
        write(dir.join("comm"), "game.exe\n");
        write(dir.join("environ"), format!("SteamAppId={app}\0"));
    }
}

/// The code of an error result.
pub fn code_of(result: &Result<Value, fgsa_backend::RpcError>) -> String {
    match result {
        Ok(_) => "ok".to_owned(),
        Err(error) => error.code.clone(),
    }
}
