//! Updates: natizap looks for a newer release of this fork on GitHub,
//! downloads it in the background, checked against the release's
//! checksums, which must carry this fork's release signature (until the
//! fork has a key, no release is believed), and installs it the way this
//! copy was installed, when the user clicks the button.
//!
//! Nothing is looked for until the user turns the check on in the
//! settings ([`UpdateSettings`]): it tells GitHub the computer's address.
//! [`Updater`] does the work and draws what the title bar shows of it:
//! nothing while natizap is current, then a button to restart into the
//! new version. An update is never installed without that click.

mod i18n;
mod install;
mod release;
mod settings;

use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, SharedString, Task, Window, div, px, rgb};
use natizap_ui::theme::ActiveTheme as _;
use natizap_ui::{Button, ButtonSize, ButtonVariant, Keeper, Tr as _, fill};
use semver::Version;

use crate::install::{Install, Staged};
use crate::release::Release;

pub use i18n::PT_BR;
pub use settings::UpdateSettings;

/// The file, in the data folder, keeping whether natizap looks.
const SETTINGS_FILE: &str = "updates.conf";
/// The line of that file turning looking on.
const CHECK_ON: &str = "check=on";

/// Whether the user turned looking on; off when the file is missing or
/// says anything else.
fn checks_enabled(settings: &std::path::Path) -> bool {
    std::fs::read_to_string(settings)
        .is_ok_and(|text| text.lines().any(|line| line.trim() == CHECK_ON))
}

/// How long after natizap starts it first looks: opening comes first.
const FIRST_LOOK: Duration = Duration::from_secs(30);
/// How often it looks again while it stays open.
const LOOK_EVERY: Duration = Duration::from_hours(6);

/// Why an update could not be found or applied.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// GitHub could not be reached, or answered with an error.
    #[error("could not reach GitHub")]
    Http(#[from] ureq::Error),
    /// The release list was not what natizap reads.
    #[error("could not read the release")]
    Json(#[from] serde_json::Error),
    /// A release's tag is not a version.
    #[error("the release {0} has no version")]
    Version(String),
    /// A file the update needs is missing from the release.
    #[error("the release has no {0}")]
    Missing(String),
    /// A download does not match its checksum.
    #[error("{0} does not match its checksum")]
    Checksum(String),
    /// The release's checksums do not carry natizap's signature: the
    /// release was changed by someone without the release key.
    #[error("the release is not signed by natizap")]
    Unsigned(#[from] minisign_verify::Error),
    /// This fork has no release key yet, so it believes no release.
    #[error("this fork has no release key, so it installs no release")]
    NoReleaseKey,
    /// The checksums were signed for another release, named here.
    #[error("the release's signature is for {0}")]
    SignedFor(String),
    /// Writing the update failed.
    #[error("could not write the update")]
    Io(#[from] std::io::Error),
    /// The package manager or installer did not install it.
    #[error("could not install the update: {0}")]
    Install(String),
}

/// Where the update stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    /// natizap is current, or still looking.
    Current,
    /// A newer version is downloaded and ready.
    Ready {
        version: Version,
        staged: Staged,
        page: String,
    },
    /// The package manager is installing it.
    Installing,
    /// A newer version exists, to download by hand from `page`: this copy
    /// was not installed in a way natizap can update, or updating failed.
    Offered { version: Version, page: String },
}

/// Keeps natizap current, once the user allows looking. Draws the title
/// bar's update button.
#[derive(Debug)]
pub struct Updater {
    install: Install,
    stage: Stage,
    /// Where the choice to look for updates is kept.
    settings: PathBuf,
    /// Where downloaded packages are kept.
    cache: PathBuf,
    /// Dropped to stop looking.
    looking: Option<Task<()>>,
    /// Orders the writes of the choice, so the last one made is the last
    /// one kept.
    keeper: Keeper,
    /// Whether the last attempt to keep the choice failed: it would then
    /// come back as it was when natizap restarts.
    keep_failed: bool,
}

impl Updater {
    /// Starts looking for updates for the copy running from `executable`,
    /// if the user turned that on, keeping the choice in `updates.conf`
    /// and downloaded packages in `updates`, both inside `data_dir`.
    pub fn new(
        executable: &std::path::Path,
        data_dir: &std::path::Path,
        cx: &mut Context<Self>,
    ) -> Self {
        let install = Install::detect(executable);
        let settings = data_dir.join(SETTINGS_FILE);
        let cache = data_dir.join("updates");
        tracing::info!(?install, "updates");
        let looking =
            checks_enabled(&settings).then(|| Self::look(install.clone(), cache.clone(), cx));
        Self {
            install,
            stage: Stage::Current,
            settings,
            cache,
            looking,
            keeper: Keeper::default(),
            keep_failed: false,
        }
    }

    /// Whether natizap looks for updates.
    #[must_use]
    pub fn checks(&self) -> bool {
        self.looking.is_some()
    }

    /// Whether the choice could not be written to disk, so that it would
    /// be lost when natizap restarts.
    #[must_use]
    pub fn keep_failed(&self) -> bool {
        self.keep_failed
    }

    /// Starts or stops looking for updates, and keeps the choice. Asking
    /// for what it already does tries again to keep a choice that could
    /// not be kept, without changing whether it looks.
    pub fn set_checks(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.checks() {
            if self.keep_failed {
                self.keep(cx);
            }
            return;
        }
        if on {
            self.looking = Some(Self::look(self.install.clone(), self.cache.clone(), cx));
        } else {
            self.looking = None;
            self.stage = Stage::Current;
        }
        self.keep(cx);
        cx.notify();
    }

    /// Writes whether natizap looks to `updates.conf`, after any write
    /// still under way, and records whether that worked.
    fn keep(&mut self, cx: &mut Context<Self>) {
        let text = if self.checks() {
            format!("{CHECK_ON}\n")
        } else {
            "check=off\n".to_owned()
        };
        // A write under way takes this text after its own and reports.
        let Some(writer) = self.keeper.submit(text) else {
            return;
        };
        let path = self.settings.clone();
        cx.spawn(async move |this, cx| {
            let kept = cx
                .background_spawn(async move { writer.run(|text| std::fs::write(&path, text)) })
                .await;
            if let Err(error) = &kept {
                tracing::warn!(%error, "could not keep the update setting");
            }
            let _ = this.update(cx, |this, cx| {
                this.keep_failed = kept.is_err();
                cx.notify();
            });
        })
        .detach();
    }

    fn look(install: Install, cache: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        let current = Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version::new(0, 0, 0));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FIRST_LOOK).await;
            loop {
                let (install, cache, current) = (install.clone(), cache.clone(), current.clone());
                let found = cx
                    .background_spawn(async move { find(&install, &cache, &current) })
                    .await;
                let stage = match found {
                    Ok(stage) => stage,
                    Err(error) => {
                        tracing::warn!(%error, "could not look for updates");
                        None
                    }
                };
                if let Some(stage) = stage {
                    let ready = matches!(stage, Stage::Ready { .. });
                    if this.update(cx, |this, cx| this.show(stage, cx)).is_err() || ready {
                        // A downloaded update waits for the restart.
                        return;
                    }
                }
                cx.background_executor().timer(LOOK_EVERY).await;
            }
        })
    }

    fn show(&mut self, stage: Stage, cx: &mut Context<Self>) {
        self.stage = stage;
        cx.notify();
    }

    /// Starts `executable`, the new version, in place of this one.
    fn relaunch(executable: PathBuf, cx: &mut Context<Self>) {
        cx.set_restart_path(executable);
        cx.restart();
    }

    /// Restarts into the update, putting it in place first: swapped in for
    /// an AppImage or an archive's executable, installed for a package; or
    /// opens the release page when it must be downloaded by hand.
    fn apply(&mut self, cx: &mut Context<Self>) {
        match self.stage.clone() {
            Stage::Ready {
                staged: Staged::Replace { prepared, target },
                version,
                page,
            } => match Install::swap_in(&prepared, &target) {
                Ok(()) => Self::relaunch(target, cx),
                Err(error) => self.failed(&error, version, page, cx),
            },
            Stage::Ready {
                staged: Staged::Installer(file),
                version,
                page,
            } => {
                if matches!(self.install, Install::Setup) {
                    match Install::run_setup(&file) {
                        Ok(()) => cx.quit(),
                        Err(error) => self.failed(&error, version, page, cx),
                    }
                    return;
                }
                self.stage = Stage::Installing;
                cx.notify();
                let install = self.install.clone();
                cx.spawn(async move |this, cx| {
                    let installed = cx
                        .background_spawn(async move { install.install_package(&file) })
                        .await;
                    let _ = this.update(cx, |this, cx| match installed {
                        Ok(executable) => Self::relaunch(executable, cx),
                        Err(error) => this.failed(&error, version, page, cx),
                    });
                })
                .detach();
            }
            Stage::Offered { page, .. } => cx.open_url(&page),
            Stage::Current | Stage::Installing => {}
        }
    }

    fn failed(
        &mut self,
        error: &UpdateError,
        version: Version,
        page: String,
        cx: &mut Context<Self>,
    ) {
        tracing::error!(%error, "update not installed");
        self.show(Stage::Offered { version, page }, cx);
    }
}

/// The update for `install`, newer than `current`, downloaded when this
/// copy can install it; `None` when natizap is current.
fn find(
    install: &Install,
    cache: &std::path::Path,
    current: &Version,
) -> Result<Option<Stage>, UpdateError> {
    let release = Release::latest()?;
    if release.version <= *current {
        return Ok(None);
    }
    tracing::info!(version = %release.version, "a newer natizap is out");
    let offered = Stage::Offered {
        version: release.version.clone(),
        page: release.page.clone(),
    };
    match install.stage(&release, cache) {
        Ok(Some(staged)) => Ok(Some(Stage::Ready {
            version: release.version,
            staged,
            page: release.page,
        })),
        Ok(None) => Ok(Some(offered)),
        Err(error) => {
            tracing::error!(%error, "could not download the update");
            Ok(Some(offered))
        }
    }
}

impl Render for Updater {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let (note, action): (SharedString, Option<&'static str>) = match &self.stage {
            Stage::Current => return div().into_any_element(),
            Stage::Ready { version, .. } => (
                fill(
                    cx.tr("natizap {version} is ready"),
                    &[("version", &version.to_string())],
                )
                .into(),
                Some("Restart"),
            ),
            Stage::Installing => (cx.tr("Installing the update…").into(), None),
            Stage::Offered { version, .. } => (
                fill(
                    cx.tr("natizap {version} is out"),
                    &[("version", &version.to_string())],
                )
                .into(),
                Some("Download"),
            ),
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgb(theme.muted))
                    .child(note),
            )
            .children(action.map(|label| {
                Button::new("update")
                    .label(cx.tr(label))
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Primary)
                    .on_click(cx.listener(|this, _, _, cx| this.apply(cx)))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(name: &str, text: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("natizap-update-{}-{name}", std::process::id()));
        if let Err(error) = std::fs::write(&path, text) {
            panic!("the temp folder is not writable: {error}");
        }
        path
    }

    #[test]
    fn looking_is_off_without_a_file_or_with_check_off() {
        let missing = std::env::temp_dir().join("natizap-update-no-such-file.conf");
        assert!(!checks_enabled(&missing));
        let off = kept("off", "check=off\n");
        assert!(!checks_enabled(&off));
        let on = kept("on", "check=on\n");
        assert!(checks_enabled(&on));
        let _ = (std::fs::remove_file(off), std::fs::remove_file(on));
    }
}
