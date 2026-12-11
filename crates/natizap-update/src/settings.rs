//! The updates page of the settings window.

use gpui::prelude::*;
use gpui::{Context, Entity, div, px, rgb};
use natizap_ui::theme::ActiveTheme as _;
use natizap_ui::{Button, ButtonSize, ButtonVariant, Switch, Tr as _};

use crate::Updater;

/// Turns looking for updates on or off: the updates page of the settings
/// window.
#[derive(Debug)]
pub struct UpdateSettings {
    updater: Entity<Updater>,
}

impl UpdateSettings {
    /// Shows and changes whether `updater` looks for updates.
    pub fn new(updater: Entity<Updater>, cx: &mut Context<Self>) -> Self {
        cx.observe(&updater, |_, _, cx| cx.notify()).detach();
        Self { updater }
    }
}

impl Render for UpdateSettings {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let on = self.updater.read(cx).checks();
        let failed = self.updater.read(cx).keep_failed();
        let updater = self.updater.clone();
        let retry = self.updater.clone();
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_5()
            .py_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(cx.tr("Look for updates"))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgb(theme.muted))
                            .child(cx.tr(
                            "Asks GitHub for new releases of this fork, which learns your address. \
                                 Nothing is installed until you click.",
                        )),
                    )
                    .when(failed, |text| {
                        text.child(
                            div()
                                .text_size(px(12.5))
                                .text_color(rgb(theme.alert))
                                .child(cx.tr("Could not save this choice: it returns on restart.")),
                        )
                    }),
            )
            .when(failed, |row| {
                row.child(
                    Button::new("keep-updates-again")
                        .label(cx.tr("Try again"))
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Secondary)
                        .on_click(move |_, _, cx| {
                            // Asking for what it already does tries again to
                            // keep the choice.
                            retry.update(cx, |updater, cx| {
                                updater.set_checks(updater.checks(), cx);
                            });
                        }),
                )
            })
            .child(
                Switch::new("look-for-updates", on).on_toggle(move |on, _, cx| {
                    updater.update(cx, |updater, cx| updater.set_checks(on, cx));
                }),
            )
    }
}
