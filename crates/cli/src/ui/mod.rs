pub mod badges;
pub mod banner;
pub mod card;
pub mod colors;
pub mod describe;
pub mod format;
pub mod gate;
pub mod notify;
pub mod prompt;
pub mod response;
pub mod table;

pub use badges::{
    badge_error, badge_ready, badge_step, badge_unreachable, badge_warn, status_pill,
};
pub use banner::{render_hero, render_update_banner};
pub use card::Card;
pub use colors::visible_width;
pub use describe::{print_key_values, print_section};
pub use format::{FormatArgs, OutputFormat};
pub use notify::Notify;
pub use prompt::{
    ClackOption, ClackSpinner, S_BAR, S_BAR_END, S_BAR_START, clack_block, clack_cancel,
    clack_confirm, clack_intro, clack_multiselect, clack_note, clack_outro, clack_password,
    clack_select, clack_step_err, clack_step_info, clack_step_ok, clack_step_skip, clack_step_warn,
    clack_text, is_interactive_tty, prompt_input, prompt_password, prompt_select, strip_ansi_codes,
};
pub use response::{
    ActionEnvelope, CliRender, respond, respond_action, respond_error, respond_with,
};
pub use table::{
    Column, NetworkEndpoint, Table, TabularRow, create_network_topology_card, create_tabular_card,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_network_topology_card_standby() {
        let endpoints = [NetworkEndpoint::new(
            "Gateway API",
            "127.0.0.1:8765",
            "Local Gateway (HTTP/SSE/WS)",
            false,
        )];

        let card = create_network_topology_card("LOCAL GATEWAY LISTENER", &endpoints, None);
        let rendered = card.render();

        assert!(rendered.contains("LOCAL GATEWAY LISTENER"));
        assert!(rendered.contains("STANDBY"));
        assert!(rendered.contains("PROTOCOL"));
        assert!(rendered.contains("ENDPOINT"));
        assert!(rendered.contains("ROLE / TARGET"));
        assert!(rendered.contains("STATUS"));
        assert!(rendered.contains("Gateway API"));
        assert!(rendered.contains("127.0.0.1:8765"));
        assert!(rendered.contains("Local Gateway (HTTP/SSE/WS)"));
    }

    #[test]
    fn test_create_network_topology_card_active() {
        let endpoints = [NetworkEndpoint::new(
            "Gateway API",
            "127.0.0.1:8765",
            "Local Gateway (HTTP/SSE/WS)",
            true,
        )];

        let card = create_network_topology_card(
            "LOCAL GATEWAY LISTENER",
            &endpoints,
            Some("Custom footer tip"),
        );
        let rendered = card.render();

        assert!(rendered.contains("ACTIVE WORKLOADS"));
        assert!(rendered.contains("ACTIVE"));
        assert!(rendered.contains("Custom footer tip"));
    }

    #[test]
    fn test_visible_width_ansi_stripping() {
        let badge = badge_ready("ACTIVE");
        assert_eq!(visible_width(&badge), 8); // '●' (1) + ' ' (1) + 'ACTIVE' (6)

        let standby = badge_unreachable("STANDBY");
        assert_eq!(visible_width(&standby), 9); // '○' (1) + ' ' (1) + 'STANDBY' (7)
    }

    #[test]
    fn test_create_tabular_card_generic() {
        let rows = vec![
            TabularRow::new(
                "Desktop",
                "NODE-LOCAL",
                "Local Node Host",
                badge_ready("READY"),
            ),
            TabularRow::new(
                "Gateway Target",
                "127.0.0.1:8765",
                "Local Gateway API",
                badge_ready("REACHABLE"),
            ),
        ];
        let card = create_tabular_card(
            "SYSTEM & LOCAL TOPOLOGY",
            Some(badge_ready("LOCAL")),
            ["COMPONENT", "IDENTITY / TARGET", "ROLE / DETAILS", "STATUS"],
            &rows,
            Some("System operational"),
            72,
        );
        let rendered = card.render();
        assert!(rendered.contains("SYSTEM & LOCAL TOPOLOGY"));
        assert!(rendered.contains("LOCAL"));
        assert!(rendered.contains("Desktop"));
        assert!(rendered.contains("NODE-LOCAL"));
        assert!(rendered.contains("Local Node Host"));
        assert!(rendered.contains("READY"));
        assert!(rendered.contains("System operational"));
    }
}
