use tray_icon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub struct TrayController {
    pub tray: TrayIcon,
    pub id_show: MenuId,
    pub id_game_boost: MenuId,
    pub id_cooler_boost: MenuId,
    pub id_free_mem: MenuId,
    pub id_toggle_hud: MenuId,
    pub id_perf_extreme: MenuId,
    pub id_perf_balanced: MenuId,
    pub id_perf_silent: MenuId,
    pub id_perf_battery: MenuId,
    pub id_quit: MenuId,
}

#[derive(Clone)]
pub struct TrayMenuIds {
    pub id_show: MenuId,
    pub id_game_boost: MenuId,
    pub id_cooler_boost: MenuId,
    pub id_free_mem: MenuId,
    pub id_toggle_hud: MenuId,
    pub id_perf_extreme: MenuId,
    pub id_perf_balanced: MenuId,
    pub id_perf_silent: MenuId,
    pub id_perf_battery: MenuId,
    pub id_quit: MenuId,
}

impl TrayController {
    pub fn create() -> Option<Self> {
        let menu = Menu::new();
        let item_show = MenuItem::new("Mostra / Nascondi MSI Control", true, None);
        let item_gb = MenuItem::new("Gaming Boost (Attiva / Ripristina)", true, None);
        let item_cb = MenuItem::new("Toggle Cooler Boost", true, None);
        let item_mem = MenuItem::new("Libera RAM", true, None);
        let item_hud = MenuItem::new("Toggle Overlay HUD", true, None);

        let sub_perf = Submenu::new("Scenario Prestazioni", true);
        let item_p_ext = MenuItem::new("Extreme Performance", true, None);
        let item_p_bal = MenuItem::new("Balanced", true, None);
        let item_p_sil = MenuItem::new("Silent", true, None);
        let item_p_bat = MenuItem::new("Super Battery", true, None);
        let _ = sub_perf.append(&item_p_ext);
        let _ = sub_perf.append(&item_p_bal);
        let _ = sub_perf.append(&item_p_sil);
        let _ = sub_perf.append(&item_p_bat);

        let item_quit = MenuItem::new("Esci", true, None);

        let id_show = item_show.id().clone();
        let id_game_boost = item_gb.id().clone();
        let id_cooler_boost = item_cb.id().clone();
        let id_free_mem = item_mem.id().clone();
        let id_toggle_hud = item_hud.id().clone();
        let id_perf_extreme = item_p_ext.id().clone();
        let id_perf_balanced = item_p_bal.id().clone();
        let id_perf_silent = item_p_sil.id().clone();
        let id_perf_battery = item_p_bat.id().clone();
        let id_quit = item_quit.id().clone();

        let _ = menu.append(&item_show);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item_gb);
        let _ = menu.append(&item_cb);
        let _ = menu.append(&item_mem);
        let _ = menu.append(&item_hud);
        let _ = menu.append(&sub_perf);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item_quit);

        let icon = build_procedural_icon();
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("MSI Control Center")
            .with_icon(icon)
            .build()
            .ok()?;

        Some(Self {
            tray,
            id_show,
            id_game_boost,
            id_cooler_boost,
            id_free_mem,
            id_toggle_hud,
            id_perf_extreme,
            id_perf_balanced,
            id_perf_silent,
            id_perf_battery,
            id_quit,
        })
    }

    pub fn menu_ids(&self) -> TrayMenuIds {
        TrayMenuIds {
            id_show: self.id_show.clone(),
            id_game_boost: self.id_game_boost.clone(),
            id_cooler_boost: self.id_cooler_boost.clone(),
            id_free_mem: self.id_free_mem.clone(),
            id_toggle_hud: self.id_toggle_hud.clone(),
            id_perf_extreme: self.id_perf_extreme.clone(),
            id_perf_balanced: self.id_perf_balanced.clone(),
            id_perf_silent: self.id_perf_silent.clone(),
            id_perf_battery: self.id_perf_battery.clone(),
            id_quit: self.id_quit.clone(),
        }
    }

    pub fn update_tooltip(&self, cpu_temp: u8, gpu_temp: u8, cpu_rpm: i32, cooler_boost: bool) {
        let cb = if cooler_boost { " [CB]" } else { "" };
        let tip = format!("MSI Control{cb} · CPU {cpu_temp}°C ({cpu_rpm} RPM) · GPU {gpu_temp}°C");
        let _ = self.tray.set_tooltip(Some(tip));
    }
}

fn build_procedural_icon() -> Icon {
    let rgba = include_bytes!("../../../assets/app_icon_32.rgba").to_vec();
    Icon::from_rgba(rgba, 32, 32).unwrap()
}
