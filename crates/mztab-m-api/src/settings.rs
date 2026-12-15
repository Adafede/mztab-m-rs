//! Validation layer and severity override configuration.

use alloc::borrow::ToOwned as _;

use mztab_m::validate::Config;
use mztab_m::{Code, Severity};

use super::{Error, Layer};

/// How to validate: the last layer to run and the severity settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The last layer to run.
    pub layer: Layer,
    /// Severity overrides and disabled codes.
    pub config: Config,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            layer: Layer::Semantic,
            config: Config::default(),
        }
    }
}

impl Settings {
    /// Settings that run up to the layer named `layer` and apply each
    /// `(CODE, LEVEL)` override in order: what a binding builds from its
    /// `layer` and `severities` arguments.
    ///
    /// ```
    /// use mztab_m::Code;
    /// use mztab_m_api::{Layer, Settings};
    ///
    /// let settings = Settings::parse("syntax", [("MZT-X002", "off")])?;
    /// assert_eq!(settings.layer, Layer::Syntax);
    /// assert_eq!(settings.config.severity_of(Code::CvUnused), None);
    /// # Ok::<(), mztab_m_api::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`Error::Layer`] if `layer` names no layer; otherwise the first
    /// error of [`set_code`](Self::set_code).
    pub fn parse<'a>(
        layer: &str,
        overrides: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Self, Error> {
        overrides.into_iter().try_fold(
            Self::default().named_layer(layer)?,
            |settings, (id, level)| settings.set_code(id, level),
        )
    }

    /// With the layer named `name` (`syntax`, `structure` or `semantic`) as
    /// the last layer.
    ///
    /// # Errors
    ///
    /// [`Error::Layer`] if `name` names no layer.
    pub fn named_layer(self, name: &str) -> Result<Self, Error> {
        name.parse::<Layer>()
            .map(|layer| self.layer(layer))
            .map_err(|_| Error::Layer(name.to_owned()))
    }

    /// With `layer` as the last layer.
    #[must_use]
    pub const fn layer(mut self, layer: Layer) -> Self {
        self.layer = layer;
        self
    }

    /// With finding `id` overridden to `level` (`error`, `warning`, `info` or
    /// `off`, not reported).
    ///
    /// # Errors
    ///
    /// If `id` names no code or `level` is not a valid severity.
    pub fn set_code(mut self, id: &str, level: &str) -> Result<Self, Error> {
        let code: Code = id.parse().map_err(|_| Error::Code(id.to_owned()))?;
        self.config = if level == "off" {
            self.config.without(code)
        } else {
            let parsed = level
                .parse::<Severity>()
                .map_err(|_| Error::Severity(level.to_owned()))?;
            self.config.with_severity(code, parsed)
        };
        Ok(self)
    }

    /// With `CODE=LEVEL` applied: LEVEL is `error`, `warning`, `info` or
    /// `off` (not reported).
    ///
    /// ```
    /// use mztab_m::Code;
    /// use mztab_m_api::Settings;
    ///
    /// let settings = Settings::default().set("MZT-X002=off")?;
    /// assert_eq!(settings.config.severity_of(Code::CvUnused), None);
    /// # Ok::<(), mztab_m_api::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// If `setting` is not of the form `CODE=LEVEL`, names no code, or `LEVEL`
    /// is not a valid severity or `off`.
    pub fn set(self, setting: &str) -> Result<Self, Error> {
        let (id, level) = setting
            .split_once('=')
            .ok_or_else(|| Error::Setting(setting.to_owned()))?;
        self.set_code(id, level)
    }
}
