use msi_ec_core::config::Language;

#[derive(Clone, Copy)]
pub struct Strings {
    pub nav_dashboard: &'static str,
    pub nav_gaming: &'static str,
    pub nav_fans: &'static str,
    pub nav_perf: &'static str,
    pub nav_hardware: &'static str,
    pub nav_automation: &'static str,
    pub nav_display_rgb: &'static str,
    pub nav_overlay: &'static str,
    pub nav_ec_inspector: &'static str,
    pub nav_settings: &'static str,
    pub read_only_badge: &'static str,
}

impl Strings {
    pub fn get(lang: Language) -> Self {
        match lang {
            Language::It => Self {
                nav_dashboard: "Dashboard",
                nav_gaming: "Gaming",
                nav_fans: "Curve Ventole",
                nav_perf: "Scenari & Batteria",
                nav_hardware: "Hardware & Extra",
                nav_automation: "Smart Scenario",
                nav_display_rgb: "Display & RGB",
                nav_overlay: "Overlay HUD & FPS",
                nav_ec_inspector: "EC Inspector",
                nav_settings: "Impostazioni",
                read_only_badge: "SOLA LETTURA",
            },
            Language::En => Self {
                nav_dashboard: "Dashboard",
                nav_gaming: "Gaming",
                nav_fans: "Fan Curves",
                nav_perf: "Scenarios & Battery",
                nav_hardware: "Hardware & Extras",
                nav_automation: "Smart Scenario",
                nav_display_rgb: "Display & RGB",
                nav_overlay: "HUD Overlay & FPS",
                nav_ec_inspector: "EC Inspector",
                nav_settings: "Settings",
                read_only_badge: "READ ONLY",
            },
        }
    }
}
