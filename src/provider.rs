use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::{QrConfig, QrManager};

/// Registers the package: its config, translations, the manager, the `qr_code()` template
/// function and the `qr:make` command.
/// Booting checks every `qr` setting, so a bad value stops the deploy instead of the first
/// request.
#[derive(Debug, Clone, Copy, Default)]
pub struct QrServiceProvider;

impl ServiceProvider for QrServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        crate::register_translations();
        // An invalid name registers nothing here; `boot` then names the setting.
        let function = app
            .config()
            .section::<QrConfig>()
            .template_function()
            .map(str::to_owned);
        if let Some(name) = function.filter(|_| app.config().section::<QrConfig>().check().is_ok()) {
            crate::template::register(app.views(), name);
        }
        app.instance(QrManager);
        app.discover(env!("CARGO_CRATE_NAME"));
    }

    // The trait's `boot` is async; the check only reads the configuration.
    #[allow(clippy::unused_async_trait_impl)]
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config().section::<QrConfig>().check()?;
        Ok(())
    }
}
